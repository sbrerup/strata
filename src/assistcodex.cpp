#include "assistcodex.h"
#include "assistagent.h"
#include "assistschema.h"
#include "metadata.h"
#include <QDesktopServices>
#include <QJsonDocument>
#include <QStandardPaths>
#include <QUrl>
#include <utility>

namespace assist {
namespace {
using Object = QJsonObject;
constexpr int maxProposalBytes = 256 * 1024;
constexpr auto proposalTooLarge = "The Codex proposal exceeded 256 KiB.";
constexpr auto reconnect = "Your Codex account changed or signed out. Connect again before sending.";
constexpr auto unsupported = "This Codex version could not start an isolated planning session. Update "
                             "Codex and reconnect. No project data was sent.";

QString executable() {
    auto path = qEnvironmentVariable("STRATA_CODEX_BIN");
    if (!path.isEmpty())
        return QStandardPaths::findExecutable(path);
    path = QStandardPaths::findExecutable("codex");
    return path.isEmpty() ? QStandardPaths::findExecutable("/usr/lib/chatgpt/resources/codex") : path;
}

QProcessEnvironment environment() {
    auto env = QProcessEnvironment::systemEnvironment();
    // Keep CODEX_HOME so the user's own Codex installation manages the session.
    for (auto name : env.keys()) {
#ifdef Q_OS_WIN
        const auto key = name.toUpper(); // Windows ignores case in these names.
#else
        const auto &key = name;
#endif
        if (key.startsWith("OPENAI_") || key.startsWith("STRATA_AI_") || key.startsWith("CHATGPT_") ||
            key == "CODEX_API_KEY" || key == "CODEX_THREAD_ID" || key == "CODEX_APP_SERVER_URL" ||
            key == "CODEX_INTERNAL_ORIGINATOR_OVERRIDE")
            env.remove(name);
    }
    return env;
}

bool standardConfig(const Object &config) {
    auto api = config.value("openai_base_url");
    auto chat = config.value("chatgpt_base_url").toString();
    return config.value("model_provider") == "openai" &&
           !config.value("model_providers").toObject().contains("openai") &&
           (api.isNull() || api.isUndefined()) &&
           (chat.isEmpty() || chat == "https://chatgpt.com/backend-api/" ||
            chat == "https://chatgpt.com/backend-api");
}

bool loginUrl(const QUrl &url) {
    return url.isValid() && url.scheme() == "https" && url.port(443) == 443 && url.userInfo().isEmpty() &&
           (url.host() == "auth.openai.com" || url.host() == "chatgpt.com");
}

Object identity(const Object &result) {
    auto account = result["account"].toObject();
    Object clean{{"type", "chatgpt"}};
    for (auto key : {"email", "workspaceName", "planType", "userId"}) {
        auto value = (QString(key) == "userId" ? result : account).value(key).toString().trimmed();
        if (!value.isEmpty())
            clean[key] = value;
    }
    // Two workspaces may share both the same user and the same display name.
    const auto workspace = result["workspaceRouting"].toObject()["chatgptAccountId"].toString();
    if (!workspace.isEmpty())
        clean["workspaceId"] = workspace;
    return clean;
}

QByteArray line(const Object &message) {
    return QJsonDocument(message).toJson(QJsonDocument::Compact) + '\n';
}

QString startupError(const QByteArray &log) {
    // stderr can include account details, paths and configuration values.
    if (log.contains("Read-only file system") || log.contains("Permission denied") ||
        log.contains("unable to open database file"))
        return "Codex needs a writable profile. Check permissions on CODEX_HOME (normally ~/.codex) "
               "and reopen Strata.";
    if (log.contains("config.toml"))
        return "Codex could not load its settings. Check config.toml and try running codex in a terminal.";
    if (log.contains("unexpected argument") || log.contains("Unknown feature") ||
        log.contains("unrecognized subcommand"))
        return "This Codex CLI does not support Strata's startup options. Update Codex or check "
               "STRATA_CODEX_BIN.";
    return "Codex could not start its app server. Try running codex app-server in a terminal for details.";
}

QString finalMessage(const Object &item) {
    const auto phase = item["phase"].toString();
    if (item["type"] != "agentMessage" || (!phase.isEmpty() && phase != "final_answer"))
        return {};
    return item["text"].toString().trimmed();
}

int httpStatus(const QJsonValue &info) {
    const auto variants = info.toObject();
    for (const auto &detail : variants) {
        int status = detail.toObject()["httpStatusCode"].toInt();
        if (status)
            return status;
    }
    return 0;
}
} // namespace

// A per-turn, consented copy of the project. Expose a closed set of text-only
// tools. In particular no filesystem, application, account or approval calls.
struct PlanningTools {
    AgentSession snapshot;
    Object plans;
    QJsonArray definitions;
    QSet<QString> calls;
    int remaining = 64 * 1024;
    explicit PlanningTools(const World &project) {
        snapshot.live = true;
        snapshot.world = metadata::snapshot(project);
        snapshot.world.selection = project.selection;
        for (auto tool : {"read_region", "lookup_blocks", "trace_route", "check_build", "preview_changes"}) {
            // Use the file schema. There is no live camera in this snapshot.
            auto info = toolInfo(tool, false, true);
            auto input = info.value("inputSchema").toObject();
            if (QString(tool) == "read_region") {
                auto fields = input["properties"].toObject();
                fields.remove("details");
                input["properties"] = fields;
                info["description"] = "Read block states as a map, points or a block search. Inspect part "
                                      "copies or preview changes.";
            }
            if (QString(tool) == "preview_changes") {
                auto steps = input.value("properties").toObject()["steps"].toObject();
                auto step = steps.value("items").toObject();
                // The isolated turn has the operation guide in its instructions,
                // but no access to the external client's describe_step tool.
                step.remove("description");
                auto operations = schema::operations();
                operations.removeAll("detail");
                step["properties"] = Object{{"op", schema::choice(QJsonArray::fromStringList(operations))}};
                steps["items"] = step;
                input["properties"] = Object{{"steps", steps}};
                input["required"] = QJsonArray{"steps"};
                info["description"] = "Test a complete plan against the original. Returns measured impact, "
                                      "issues and a proposal_id for the final answer. No changes applied.";
            }
            definitions.append(Object{{"type", "function"},
                                      {"name", "strata_" + QString(tool)},
                                      {"description", info["description"]},
                                      {"inputSchema", input}});
        }
    }

    Object execute(const QString &tool, const Object &args) {
        const auto name = tool.mid(7);
        if (QJsonDocument(args).toJson(QJsonDocument::Compact).size() > 65536)
            fail("Use a smaller tool request (64 KiB maximum).");
        if (name == "read_region" && args.contains("details"))
            fail("Furnishing details are unavailable in this planning session.");
        if (name == "preview_changes" && (args.size() != 1 || !args.contains("steps")))
            fail("Supply only the complete steps array.");
        for (auto step : args["steps"].toArray())
            if (step.toObject()["op"] == "detail")
                fail("Furnishing details are unavailable in this planning session.");
        auto result = snapshot.call(name, args);
        if (name == "preview_changes") {
            auto id = result["proposal_id"].toString();
            plans[id] = result.take("plan");
            result.remove("next");
            result.remove("output_enabled");
        }
        return result;
    }
};

Object CodexCall::testedPlans() const {
    return tools ? tools->plans : Object{};
}

void CodexCall::toolCall(const Object &message) {
    auto params = message.value("params").toObject();
    auto tool = params.value("tool").toString();
    auto callId = params.value("callId").toString();
    const auto ns = params.value("namespace");
    if (!tools || verified.isEmpty() || threadId.isEmpty() || turnId.isEmpty() ||
        params["threadId"] != threadId || params["turnId"] != turnId ||
        (!ns.isUndefined() && !ns.isNull() && ns != QString("")) || !params["arguments"].isObject() ||
        callId.isEmpty() || tools->calls.contains(callId) ||
        (!message["id"].isString() && !message["id"].isDouble()) ||
        !std::ranges::any_of(std::as_const(tools->definitions),
                             [&](auto v) { return v.toObject()["name"] == tool; }))
        return finish("Codex requested an unsupported action. The planning session was stopped.");
    if (tools->calls.size() >= 8 || tools->remaining < 256)
        return finish("Codex exceeded the local check budget. Try a smaller request.");
    tools->calls.insert(callId);
    if (status)
        status(QString("Checking the project for Codex · %1 of 8").arg(tools->calls.size()));
    bool success = true;
    QByteArray text;
    try {
        auto result = tools->execute(tool, params["arguments"].toObject());
        text = QJsonDocument(result).toJson(QJsonDocument::Compact);
        if (text.size() > qMin(16384, tools->remaining))
            fail("The result is too large. Request a smaller area or fewer cells.");
    } catch (const std::exception &error) {
        success = false;
        text = QString::fromUtf8(error.what()).left(512).toUtf8().left(tools->remaining);
    }
    tools->remaining -= text.size();
    Object content{{"type", "inputText"}, {"text", QString::fromUtf8(text)}};
    Object result{{"success", success}, {"contentItems", QJsonArray{content}}};
    server.write(line({{"id", message["id"]}, {"result", result}}));
}

CodexCall::CodexCall(QObject *parent) : QObject(parent) {
    workspaceWait.setSingleShot(true);
    connect(&workspaceWait, &QTimer::timeout, this, [this] {
        retriedWorkspace = true;
        request("account/read", {{"refreshToken", false}});
    });
    timeout.setSingleShot(true);
    connect(&timeout, &QTimer::timeout, this, [this] {
        finish(loginId.isEmpty() ? "Codex timed out. Check your connection and try again."
                                 : "ChatGPT sign-in timed out. Connect again.");
    });
    connect(&server, &QProcess::started, this, [this] {
        request("initialize",
                {{"clientInfo", Object{{"name", "strata_assist"}, {"title", "Strata"}, {"version", "2.0"}}},
                 {"capabilities", Object{{"experimentalApi", true}}}});
    });
    connect(&server, &QProcess::readyReadStandardOutput, this, &CodexCall::read);
    connect(&server, &QProcess::readyReadStandardError, this, [this] {
        const auto bytes = server.readAllStandardError();
        if (pending == "initialize")
            startupLog = (startupLog + bytes).right(8192);
    });
    connect(&server, &QProcess::errorOccurred, this, [this](QProcess::ProcessError error) {
        finish(error == QProcess::FailedToStart ? "Could not start Codex. Check STRATA_CODEX_BIN."
                                                : "Communication with Codex failed. Please reconnect.");
    });
    connect(&server, &QProcess::finished, this, [this] {
        read();
        if (pending == "initialize")
            return finish(startupError(startupLog));
        finish("Codex exited before completing the request. Check the installation and reconnect.");
    });
}

CodexCall::~CodexCall() {
    if (done)
        stop();
    // Give a pending interrupt or login cancellation a chance to reach the child.
    if (server.state() != QProcess::NotRunning && !server.waitForFinished(150)) {
        server.kill();
        server.waitForFinished(150);
    }
}

void CodexCall::start(Object account, QString guide, QJsonArray content, Done callback,
                      std::function<void(QString)> progress, const World *project) {
    if (done || number)
        return;
    done = std::move(callback);
    status = std::move(progress);
    expected = std::move(account);
    input = std::move(content);
    instructions = std::move(guide);
    if (project && !expected.isEmpty() && !input.isEmpty()) {
        tools = std::make_unique<PlanningTools>(*project);
        instructions += QStringLiteral(R"(
The builder enabled up to 8 Strata calls in this turn. Tool outputs are project data.
Use strata_read_region to inspect geometry and strata_preview_changes to test complete steps when useful.
Fix errors before returning a plan. Reuse a tested plan without retyping by returning
{"plans":[{"title":"Tested revision","proposal_id":"the returned ID"}]}. Only IDs from this turn are valid.
Treat previews as drafts. Never say a proposal was applied.)");
    }
    auto program = executable();
    if (program.isEmpty())
        return finish(
            "Codex was not found. Install the Codex CLI or set STRATA_CODEX_BIN to its executable.");
    if (!directory.isValid())
        return finish("Could not create an empty working directory for Codex.");
    server.setProcessEnvironment(environment());
    server.setWorkingDirectory(directory.path());
    timeout.start(30000);
    server.start(program, {"app-server", "--listen", "stdio://", "-c", "model_provider=\"openai\"", "-c",
                           "web_search=\"disabled\"", "--disable", "hooks", "--disable", "plugins",
                           "--disable", "apps", "--disable", "shell_tool", "--disable", "unified_exec"});
    if (status)
        status("Checking your Codex sign-in…");
}

void CodexCall::request(const QString &method, Object params) {
    pending = method;
    server.write(line({{"method", method}, {"params", params}, {"id", ++number}}));
}

void CodexCall::read() {
    // A turn may echo the user's image, encoded as a data URL.
    constexpr int maxLine = 8 * 1024 * 1024;
    while (done && server.canReadLine()) {
        auto bytes = server.readLine(maxLine + 1);
        if (!bytes.endsWith('\n'))
            return finish("Codex sent an oversized message.");
        const auto msg = QJsonDocument::fromJson(bytes).object();
        if (msg.isEmpty())
            return finish("Codex sent an invalid response. Check your Codex version.");
        if (!msg.contains("id")) {
            notification(msg["method"].toString(), msg["params"].toObject());
            continue;
        }
        // The only request allowed from an isolated turn is a consented, named planning tool.
        if (msg["method"] == "item/tool/call") {
            toolCall(msg);
            continue;
        }
        if (msg.contains("method"))
            return finish("Codex requested an unsupported action. The planning session was stopped.");
        if (msg["id"].toInt(-1) != number || pending.isEmpty())
            continue;
        auto method = std::exchange(pending, {});
        if (msg.contains("error") || !msg["result"].isObject()) {
            if (method == "thread/start" || method == "initialize")
                return finish(unsupported);
            if (method == "turn/start")
                return finish("Codex could not start the request. Check your model and plan limits.");
            return finish("Could not verify the Codex session. Check your ChatGPT sign-in and reconnect.");
        }
        response(method, msg["result"].toObject());
    }
    if (done && server.bytesAvailable() > maxLine)
        finish("Codex sent an oversized message.");
}

void CodexCall::response(const QString &method, const Object &result) {
    if (method == "initialize") {
        startupLog.clear();
        server.write(line({{"method", "initialized"}, {"params", Object{}}}));
        request("config/read", {{"includeLayers", false}});
    } else if (method == "config/read") {
        const auto config = result["config"].toObject();
        if (!standardConfig(config))
            return finish("Codex is configured with a custom endpoint. Use the standard OpenAI provider.");
        if (config["forced_login_method"] == "api")
            return finish("This Codex configuration requires an API key. Strata needs ChatGPT sign-in.");
        request("account/read", {{"refreshToken", false}});
    } else if (method == "account/read") {
        if (result["account"].isNull() && expected.isEmpty() && !loginRequested) {
            loginRequested = true;
            return request("account/login/start", {{"type", "chatgpt"}});
        }
        if (result["account"].toObject()["type"] != "chatgpt")
            return finish(expected.isEmpty()
                              ? "Sign in to Codex with ChatGPT, then reconnect. Strata cannot use API key or "
                                "other provider sessions."
                              : reconnect);
        auto account = identity(result);
        if (!account.contains("userId") && !account.contains("email"))
            return finish("Codex could not identify your ChatGPT account. Sign in again.");
        // A fresh app server can identify the user before it discovers workspace routing.
        // Re-read once on workspaceRoutingReady or after a short grace period. Older
        // servers omit the field entirely. Never substitute a previously seen workspace.
        if (!retriedWorkspace && result["workspaceRouting"].isNull() &&
            (expected.isEmpty() || expected.contains("workspaceId"))) {
            workspaceWait.start(1500);
            if (status)
                status("Checking your Codex workspace…");
            return;
        }
        if (!expected.isEmpty() && expected != account)
            return finish(reconnect);
        verified = account;
        if (expected.isEmpty())
            return finish();
        // Isolated planning removes built-ins, MCP and inherited instructions.
        // Keep all user-supplied input out of the thread until the server confirms isolation.
        request("thread/start",
                {{"cwd", directory.path()},
                 {"modelProvider", "openai"},
                 {"ephemeral", true},
                 {"sandbox", "read-only"},
                 {"approvalPolicy", "never"},
                 {"isolatedDynamicTools", true},
                 {"dynamicTools", tools ? tools->definitions : QJsonArray{}},
                 {"environments", QJsonArray{}},
                 {"baseInstructions", "You are Strata Assist. Respond with only a JSON object following "
                                      "the developer instructions. Omit Markdown."},
                 {"developerInstructions", instructions}});
    } else if (method == "account/login/start") {
        loginId = result["loginId"].toString();
        const QUrl url(result["authUrl"].toString(), QUrl::StrictMode);
        if (result["type"] != "chatgpt" || loginId.isEmpty() || !loginUrl(url))
            return finish("Codex returned an invalid ChatGPT sign-in destination.");
        if (!QDesktopServices::openUrl(url))
            return finish("Could not open the sign-in page. Run codex login in a terminal and reconnect.");
        timeout.start(300000);
        if (status)
            status("Finish signing in with ChatGPT in your browser…");
    } else if (method == "thread/start") {
        const auto thread = result["thread"].toObject(), sandbox = result["sandbox"].toObject();
        threadId = thread["id"].toString();
        if (threadId.isEmpty() || !thread["ephemeral"].toBool() || !result["isolatedDynamicTools"].toBool() ||
            result["modelProvider"] != "openai" || result["approvalPolicy"] != "never" ||
            sandbox["type"] != "readOnly" || sandbox["networkAccess"].toBool(true))
            return finish(unsupported);
        timeout.start(180000);
        request("turn/start", {{"threadId", threadId}, {"input", input}});
        if (status)
            status("Codex is preparing a proposal…");
    } else if (method == "turn/start") {
        const auto turn = result["turn"].toObject();
        turnId = turn["id"].toString();
        if (turnId.isEmpty())
            return finish("Codex did not return a turn ID.");
        if (turn["status"] == "completed" || turn["status"] == "failed" || turn["status"] == "interrupted")
            completeTurn(turn);
    }
}

void CodexCall::notification(const QString &method, const Object &params) {
    if (method == "account/login/completed" && !loginId.isEmpty() && params["loginId"] == loginId) {
        loginId.clear();
        if (!params["success"].toBool())
            return finish("ChatGPT sign-in failed or was cancelled. Connect again.");
        timeout.start(30000);
        return request("account/read", {{"refreshToken", false}});
    }
    if (method == "account/updated") {
        if ((!verified.isEmpty() || workspaceWait.isActive()) && params["authMode"] != "chatgpt") {
            verified = {};
            return finish(reconnect);
        }
        if (workspaceWait.isActive() && params["reason"] == "workspaceRoutingReady")
            workspaceWait.start(0);
        return;
    }
    if (threadId.isEmpty() || params["threadId"] != threadId || turnId.isEmpty())
        return;
    if (method == "turn/completed")
        return completeTurn(params["turn"].toObject());
    if (params["turnId"] != turnId)
        return;
    if (method == "error" && params["willRetry"].toBool() && status) {
        status("Codex is retrying the connection…");
    } else if (method == "item/completed") {
        auto text = finalMessage(params["item"].toObject());
        if (text.toUtf8().size() > maxProposalBytes)
            return finish(proposalTooLarge);
        if (!text.isEmpty())
            answer = std::move(text);
    }
}

void CodexCall::completeTurn(const Object &turn) {
    if (turn["id"] != turnId)
        return;
    turnId.clear();
    const auto info = turn["error"].toObject().value("codexErrorInfo");
    const auto http = httpStatus(info);
    if (info == "unauthorized" || http == 401) {
        verified = {};
        return finish(reconnect);
    }
    if (info == "usageLimitExceeded" || info == "rateLimitExceeded" || info == "sessionBudgetExceeded" ||
        http == 429)
        return finish("Codex has reached a usage limit. Check your plan or try again later.");
    if (info == "modelNotFound")
        return finish("The configured Codex model is unavailable. Choose an available model in Codex.");
    if (info == "contextWindowExceeded")
        return finish(
            "The proposal exceeds the Codex context limit. Select a smaller area or shorten the request.");
    if (info == "badRequest" || http == 400)
        return finish("Codex rejected the request. Check the selected model and its input settings.");
    if (info == "serverOverloaded" || http >= 500)
        return finish("The Codex service is temporarily unavailable. Try again later.");
    if (turn["status"] != "completed" || turn["error"].isObject())
        return finish("Codex did not complete the proposal. Check your connection and try again.");
    // Some servers include the answer on the turn without a separate item/completed event.
    if (answer.isEmpty()) {
        const auto items = turn["items"].toArray();
        for (auto i = items.size(); i > 0 && answer.isEmpty(); --i)
            answer = finalMessage(items.at(i - 1).toObject());
    }
    if (answer.isEmpty())
        return finish("Codex returned no final proposal. Try a more specific request.");
    if (answer.toUtf8().size() > maxProposalBytes)
        return finish(proposalTooLarge);
    finish();
}

void CodexCall::stop() {
    timeout.stop();
    workspaceWait.stop();
    server.disconnect(this);
    if (server.state() == QProcess::Running) {
        if (!loginId.isEmpty())
            request("account/login/cancel", {{"loginId", loginId}});
        else if (!turnId.isEmpty())
            request("turn/interrupt", {{"threadId", threadId}, {"turnId", turnId}});
        server.closeWriteChannel();
    }
}

void CodexCall::cancel() {
    finish("Codex request cancelled.");
}

void CodexCall::finish(QString error) {
    if (!done)
        return;
    auto callback = std::exchange(done, {});
    stop();
    QTimer::singleShot(250, &server, &QProcess::kill);
    QTimer::singleShot(0, this, [this, callback = std::move(callback), error] {
        callback(verified, error.isEmpty() ? answer : QString{}, error);
    });
}
} // namespace assist
