#include "assistlive.h"
#include "assistschema.h"
#include <iostream>
#include <limits>

namespace {
using Object = QJsonObject;
using Array = QJsonArray;

Object toolResult(Object data) {
    auto png = data.take("png_base64");
    auto json = QJsonDocument(data).toJson(QJsonDocument::Compact);
    Array content{Object{{"type", "text"}, {"text", QString::fromUtf8(json)}}};
    if (png.isString())
        content.append(Object{{"type", "image"}, {"mimeType", "image/png"}, {"data", png}});
    return {{"content", content}, {"structuredContent", data}, {"isError", false}};
}

Object rpcError(QJsonValue id, int code, QString message, Object details = {}) {
    Object error{{"code", code}, {"message", message}};
    if (!details.isEmpty())
        error["data"] = details;
    return {{"jsonrpc", "2.0"}, {"id", id}, {"error", error}};
}

struct Server {
    assist::AgentSession project;
    QString live;
    bool initialized = false, compact = false, pairing = false;
    static const Object &connectTool() {
        using namespace assist::schema;
        static const Object tool{
            {"name", "connect_editor"},
            {"description", "Connect this client to an open Strata project with a one-use pairing code "
                            "from the builder. Returns a project summary. A new attempt disconnects this "
                            "client from any previous project."},
            {"inputSchema", object({{"pairing_code", string(65)}}, {"pairing_code"})},
            {"annotations", Object{{"openWorldHint", false}, {"destructiveHint", false}}}};
        return tool;
    }
    QElapsedTimer window;
    int calls = 0;

    Object handle(const Object &request) {
        auto method = request.value("method").toString();
        auto id = request.value("id");
        if (request.value("jsonrpc") != "2.0" || method.isEmpty())
            return rpcError({}, -32600, "Invalid Request");
        if (id.isUndefined()) // Notifications, including notifications/initialized, have no replies.
            return {};
        if (!id.isString() && !id.isDouble())
            return rpcError({}, -32600, "Invalid request ID");
        if (request.contains("params") && !request.value("params").isObject())
            return rpcError(id, -32602, "Expected an object for params");
        auto params = request.value("params").toObject();
        auto meta = params.value("_meta").toObject();
        auto version = meta.value("io.modelcontextprotocol/protocolVersion");
        bool modern = !version.isUndefined();
        const QString current = "2026-07-28";
        const Object info{{"name", "strata"}, {"version", "2.0"}};
        const Object capabilities{{"tools", Object{}}};
        const bool editor = pairing || !live.isEmpty();
        const QString instructions = (pairing ? QString("Use connect_editor with a fresh pairing code from "
                                                        "Plan → Local agent… before project calls. ")
                                              : QString{}) +
                                     assist::agentInstructions(editor);
        auto success = [&](Object data) -> Object {
            if (modern) {
                data["resultType"] = "complete";
                data["_meta"] = Object{{"io.modelcontextprotocol/serverInfo", info}};
                if (method == "tools/list" || method == "server/discover") {
                    data["ttlMs"] = 0;
                    data["cacheScope"] = "private";
                }
            }
            return {{"jsonrpc", "2.0"}, {"id", id}, {"result", data}};
        };

        // Newer clients send versioned metadata on every request. Older clients
        // negotiate once at startup. Never infer a modern client's capabilities.
        if (modern) {
            if (version != current)
                return rpcError(id, -32022, "Unsupported protocol version",
                                {{"supported", Array{current}}, {"requested", version}});
            if (!meta.value("io.modelcontextprotocol/clientCapabilities").isObject())
                return rpcError(id, -32602, "Missing client capabilities");
            if (method == "server/discover")
                return success({{"supportedVersions", Array{current}},
                                {"capabilities", capabilities},
                                {"instructions", instructions}});
        } else if (method == "initialize") {
            const QStringList legacy{"2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"};
            auto requested = params.value("protocolVersion").toString();
            if (requested.isEmpty())
                return rpcError(id, -32602, "Missing protocolVersion");
            initialized = true;
            return success({{"protocolVersion", legacy.contains(requested) ? requested : legacy.first()},
                            {"capabilities", capabilities},
                            {"serverInfo", info},
                            {"instructions", instructions}});
        } else if (!initialized && method != "ping")
            return rpcError(id, -32600, "Initialize first or supply MCP request metadata");
        if (method == "ping")
            return success({});
        // Preserve the original full catalog. In compact mode omit tools
        // that are unavailable for the lifetime of this connection.
        const bool noSave = compact && project.output.isEmpty();
        if (method == "tools/list") {
            auto tools = assist::agentTools(editor, compact);
            if (pairing)
                tools.prepend(connectTool());
            if (noSave)
                for (int i = tools.size() - 1; i >= 0; --i)
                    if (tools.at(i).toObject()["name"] == "apply_proposal")
                        tools.removeAt(i);
            return success({{"tools", tools}});
        }
        if (method != "tools/call")
            return rpcError(id, -32601, "Method not found");
        auto name = params.value("name").toString();
        if (params.contains("arguments") && !params.value("arguments").isObject())
            return rpcError(id, -32602, "Expected a tool arguments object");
        auto args = params.value("arguments").toObject();
        const bool connecting = pairing && name == "connect_editor";
        if ((noSave && name == "apply_proposal") ||
            (!connecting && assist::toolInfo(name, editor, compact).isEmpty()))
            return rpcError(id, -32602, "Unknown tool");
        try {
            if (!window.isValid() || window.elapsed() >= 1000) {
                window.start();
                calls = 0;
            }
            if (++calls > 120)
                fail("Too many tool calls. Retry in a second.");
            if (connecting) {
                live.clear();
                assist::schema::validate(args, connectTool()["inputSchema"].toObject());
                return success(toolResult(assist::pairEditor(args["pairing_code"].toString(), live)));
            }
            if (pairing && live.isEmpty())
                fail("Use connect_editor first. In Plan → Local agent… choose Start sharing, then Copy "
                     "pairing code.");
            return success(
                toolResult(live.isEmpty() ? project.call(name, args) : assist::callLive(live, name, args)));
        } catch (const std::exception &ex) {
            Object content{{"type", "text"}, {"text", QString::fromUtf8(ex.what())}};
            return success({{"content", Array{content}}, {"isError", true}});
        }
    }
};

void configure(assist::AgentSession &project, const QStringList &args, int index) {
    if (index < args.size() && args[index] != "--output")
        project.openFile(args[index++]);
    if (index == args.size())
        return;
    if (args[index] != "--output" || index + 2 != args.size())
        fail("Usage: strata --mcp [--compact] [input.strata | input.bp | input.litematic] "
             "[--output new.strata]");
    project.output = assist::newOutput(args[index + 1], "strata");
}
} // namespace

int runAssistMcp(const QStringList &args) {
    try {
        Server server;
        server.compact = args.value(2) == "--compact";
        int index = server.compact ? 3 : 2;
        if (args.value(index) == "--editor") {
            if (index + 1 != args.size())
                fail("Usage: strata --mcp [--compact] --editor");
            server.pairing = true;
        } else if (args.value(index) == "--live") {
            if (args.size() != index + 2 || args.last().isEmpty())
                fail("Usage: strata --mcp [--compact] --live CODE");
            server.live = args.last();
        } else
            configure(server.project, args, index);
        // Keep framing bounded even when a client forgets its terminating newline.
        constexpr int maxLine = assist::maxRequest;
        QByteArray line(maxLine + 1, '\0');
        for (;;) {
            std::cin.getline(line.data(), line.size());
            if (std::cin.bad())
                return 1;
            if (std::cin.eof())
                break;
            Object reply;
            if (std::cin.fail()) {
                std::cin.clear();
                std::cin.ignore(std::numeric_limits<std::streamsize>::max(), '\n');
                reply = rpcError({}, -32600, "Request exceeds one MiB");
            } else {
                auto doc =
                    QJsonDocument::fromJson(QByteArray::fromRawData(line.data(), std::cin.gcount() - 1));
                reply = doc.isNull() ? rpcError({}, -32700, "Parse error") : server.handle(doc.object());
            }
            if (!reply.isEmpty())
                std::cout << QJsonDocument(reply).toJson(QJsonDocument::Compact).constData() << std::endl;
        }
        return 0;
    } catch (const std::exception &ex) {
        std::cerr << "Strata MCP: " << ex.what() << std::endl;
        return 1;
    }
}
