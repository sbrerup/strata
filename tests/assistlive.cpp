#include "assistpanel.h"
#include "assist.h"
#include "assistlive.h"
#include "editor.h"
#include "parts.h"
#include "planning.h"
#include <QLocalServer>
#include <iostream>

namespace {
using Object = QJsonObject;
using Array = QJsonArray;
void expect(bool pass, const QString &what) {
    if (!pass)
        fail("Local agent: " + what);
}
QByteArray compact(const Object &object) {
    return QJsonDocument(object).toJson(QJsonDocument::Compact);
}
Object parsed(const QByteArray &data) {
    return QJsonDocument::fromJson(data).object();
}
constexpr auto folderVariable = "STRATA_SHARING_DIR";

// Let the desktop event loop serve a real second process over its local socket.
QByteArray client(const QStringList &args, bool refused = false) {
    QEventLoop loop;
    QProcess process;
    QTimer watchdog;
    watchdog.setSingleShot(true);
    QObject::connect(&process, &QProcess::finished, &loop, &QEventLoop::quit);
    QObject::connect(&watchdog, &QTimer::timeout, &process, &QProcess::kill);
    process.start(QCoreApplication::applicationFilePath(), args);
    expect(process.waitForStarted(2000), "client startup");
    process.closeWriteChannel();
    watchdog.start(8000);
    if (process.state() != QProcess::NotRunning)
        loop.exec();
    auto error = process.readAllStandardError();
    expect(process.exitStatus() == QProcess::NormalExit && process.exitCode() == int(refused),
           "client exit " + QString::fromUtf8(error.left(300)));
    auto data = process.readAllStandardOutput();
    if (refused) {
        expect(data.isEmpty(), "no data after refusal");
        return error;
    }
    return data;
}
QByteArray ask(const QString &tool, const Object &args = {}, bool refused = false) {
    return client({"--agent", "--editor", tool, QString::fromUtf8(compact(args))}, refused);
}
// An agent keeps its MCP server running while the builder works.
struct Connection {
    QProcess process;
    explicit Connection(const QStringList &args) {
        process.start(QCoreApplication::applicationFilePath(), args);
        expect(process.waitForStarted(2000), "MCP startup");
    }
    ~Connection() {
        process.closeWriteChannel();
        process.waitForFinished(3000);
    }
    Object send(const QString &method, Object params = {}) {
        params["_meta"] = Object{{"io.modelcontextprotocol/protocolVersion", "2026-07-28"},
                                 {"io.modelcontextprotocol/clientCapabilities", Object{}}};
        const Object request{{"jsonrpc", "2.0"}, {"id", 1}, {"method", method}, {"params", params}};
        process.write(compact(request) + '\n');
        QEventLoop loop;
        QTimer::singleShot(8000, &loop, &QEventLoop::quit);
        QObject::connect(&process, &QProcess::readyRead, &loop, [&] {
            if (process.canReadLine())
                loop.quit();
        });
        loop.exec();
        expect(process.canReadLine(), "MCP reply to " + method);
        return parsed(process.readLine());
    }
    // The answer, or the reason for refusing one.
    QString call(const QString &tool, const Object &args = {}) {
        const auto reply = send("tools/call", {{"name", tool}, {"arguments", args}});
        if (reply.contains("error"))
            return reply["error"].toObject()["message"].toString();
        return reply["result"].toObject()["content"].toArray().first().toObject()["text"].toString();
    }
};

// Use the Local agent dialog, then close it.
void dialog(Editor &e, const QString &what, const std::function<bool(QDialog &, QCheckBox &)> &use) {
    bool pass = false;
    QTimer::singleShot(0, &e, [&] {
        auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
        if (!d)
            return;
        auto choice = d->findChild<QCheckBox *>("assistLocalAllow");
        pass = choice && use(*d, *choice);
        d->accept();
    });
    e.assistPanel->localAgent();
    expect(pass, what);
}
void allow(Editor &e, bool on) {
    dialog(e, on ? "let agents connect" : "keep agents out", [&](QDialog &, QCheckBox &choice) {
        const bool before = choice.isChecked();
        choice.click();
        return before != on && choice.isChecked() == on;
    });
}
void activate(Editor &e) {
    QThread::msleep(30); // File times show which window was used last.
    QEvent event(QEvent::WindowActivate);
    QCoreApplication::sendEvent(&e, &event);
}
} // namespace

void liveViewportChecks(Editor &e) {
    // Called with the OpenGL cottage visible in the graphics walkthrough.
    QTemporaryDir tmp;
    expect(tmp.isValid() && qputenv(folderVariable, tmp.path().toLocal8Bit()), "temporary folder");
    activate(e);
    auto close = qScopeGuard([&] {
        qunsetenv(folderVariable);
        activate(e);
    });
    const auto camera = e.v->target;
    const auto selection = e.w.selection;
    const auto output = tmp.filePath("model.png");
    const auto report =
        parsed(client({"--agent", "--editor", "render_view", R"({"viewport":true})", "--png", output}));
    auto id = report["view_id"].toString();
    QImage png(output);
    expect(!id.isEmpty() && !png.isNull() && png.width() == report["width"].toInt() &&
               png.height() == report["height"].toInt() && png.width() <= 1280 && png.height() <= 900,
           "clean viewport PNG");
    auto native = e.v->renderImage();
    if (native.size() != png.size())
        native = native.scaled(png.size(), Qt::IgnoreAspectRatio, Qt::SmoothTransformation);
    expect(native.convertToFormat(QImage::Format_RGB32) == png.convertToFormat(QImage::Format_RGB32) &&
               png.save("build/assist-viewport.png"),
           "current camera, only the model framebuffer");
    Array pixels;
    for (int y : {1, 2, 3, 4, 5})
        for (int x : {1, 2, 3, 4, 5})
            pixels.append(Array{png.width() * x / 6, png.height() * y / 6});
    auto pick = [&](const Array &points, bool invalid = false) {
        return ask("read_region", {{"pixels", points}, {"view_id", id}}, invalid);
    };
    auto hits = parsed(pick(pixels))["cells"].toArray();
    expect(hits.size() == pixels.size(), "one answer per pixel");
    int solids = 0, links = 0, misses = 0;
    for (int i = 0; i < hits.size(); ++i) {
        auto value = hits.at(i).toObject();
        auto pixel = pixels.at(i).toArray();
        auto ray = e.v->trace({int((pixel.at(0).toInt() + .5) * e.v->width() / png.width()),
                               int((pixel.at(1).toInt() + .5) * e.v->height() / png.height())});
        expect(value["pixel"].toArray() == pixel && value.contains("at") == ray.found,
               "pixel order and misses");
        if (ray.found) {
            ++solids;
            links += value.contains("link");
            expect(value["at"].toArray() == assist::point(ray.p) &&
                       value["normal"].toArray() == assist::point(ray.n) &&
                       nameOf(e.w.get(ray.p)) == "minecraft:" + value["state"].toString(),
                   "pixel agrees with the editor picker");
        } else
            ++misses;
    }
    expect(solids && links && misses && e.v->target == camera && e.w.selection == selection &&
               !e.w.revision && !e.v->clean,
           "picks include linked parts and leave the editor intact");
    pick(Array{Array{png.width(), png.height()}}, true);
    QScopedValueRollback restore(e.v->target);
    e.v->target.x += 2;
    expect(pick(pixels, true).contains("changed or expired"), "stale camera");
}

static void resourcePackChecks(Editor &e) {
    // Override the unsaved stone block with a cyan texture with a hole.
    // Both the model PNG and the probe must use the current pack even when
    // the editor changes packs between calls on the same connection.
    QTemporaryDir tmp;
    expect(tmp.isValid(), "temporary pack folder");
    auto pack = tmp.filePath("local.zip");
    auto archive = zip_open(pack.toUtf8(), ZIP_CREATE, nullptr);
    expect(archive, "create pack");
    QByteArray data;
    QBuffer buffer(&data);
    buffer.open(QIODevice::WriteOnly);
    QImage color(16, 16, QImage::Format_ARGB32);
    color.fill(Qt::cyan);
    for (int i = 6; i < 10; ++i)
        for (int j = 6; j < 10; ++j)
            color.setPixel(i, j, 0);
    expect(color.save(&buffer, "PNG") &&
               zip_file_add(archive, "pack.mcmeta", zip_source_buffer(archive, "{}", 2, 0), 0) >= 0 &&
               zip_file_add(archive, "assets/minecraft/textures/block/stone.png",
                            zip_source_buffer(archive, data.constData(), data.size(), 0), 0) >= 0 &&
               !zip_close(archive),
           "finish pack");
    Object args{{"area", Array{Array{-2, 0, 0}, Array{-2, 0, 0}}}, {"views", Array{"south"}}};
    auto holes = [&] {
        auto query = args;
        query["pixels"] = Array{Array{250, 320}, Array{420, 320}};
        auto cells = parsed(ask("render_view", query))["cells"].toArray();
        expect(cells.size() == 2 && cells.first().toObject()["state"] == "stone", "pack surface");
        return !cells.last().toObject().contains("at");
    };
    expect(!holes(), "solid stone before switching packs");
    e.assets.setPack(pack);
    auto output = tmp.filePath("stone.png");
    auto report =
        client({"--agent", "--editor", "render_view", QString::fromUtf8(compact(args)), "--png", output});
    QImage image(output);
    auto cyan = image.pixelColor(250, 320);
    expect(cyan.red() < 5 && cyan.green() > 150 && cyan.blue() > 150 &&
               image.pixel(420, 320) == image.pixel(0, 0) && !report.contains(pack.toUtf8()) && holes(),
           "live image and pixel query honor the editor's resource pack");
    e.assets.setPack({});
    expect(!holes(), "solid stone after reverting the pack");
}

// Review the pending proposal as the builder does.
static void respond(Editor &e, bool apply, bool sourceOnly = false) {
    auto review = e.assistPanel->findChild<QPushButton *>("assistLocalReview");
    bool seen = false;
    QTimer::singleShot(0, &e, [&] {
        auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
        if (!d)
            return;
        if (sourceOnly) {
            auto linked = d->findChild<QCheckBox *>("assistLinked");
            if (linked && linked->isChecked())
                linked->click();
        }
        auto button = d->findChild<QPushButton *>("assistApply");
        seen = button && button->isEnabled() && button->text().contains(sourceOnly ? "6" : "54");
        if (seen && apply)
            button->click();
        else
            d->reject();
    });
    review->click();
    expect(seen && review->isHidden(), "native review lifecycle");
}

static void liveAgentChecks(Editor &e) {
    e.load(loadFile(":/examples/Gabled Cottage.strata"));
    e.setSelection(e.w.parts.constFirst().source);
    e.apply("Unsaved work", [&] { e.w.put({-2, 0, 0}, block("stone")); });
    auto panel = e.assistPanel;
    panel->open();
    auto review = panel->findChild<QPushButton *>("assistLocalReview");
    expect(review && review->isHidden(), "no proposal yet");
    QStringList server;
    dialog(e, "agents can connect from the start", [&](QDialog &d, QCheckBox &choice) {
#ifdef Q_OS_WIN
        const QString separator = " '--' '";
#else
        const QString separator = " -- '";
#endif
        auto copied = [&](const QString &button) {
            d.findChild<QPushButton *>(button)->click();
            return QApplication::clipboard()->text();
        };
        auto registers = [&](const QString &button, const QString &expected, const QString &command) {
            const auto setup = copied(button);
            return setup == expected && setup.startsWith(command + " strata_editor" + separator) &&
                   setup.endsWith(" --mcp --compact --editor");
        };
        const auto config = parsed(copied("assistLocalMcp").toUtf8())["mcpServers"].toObject();
        const auto entry = config["strata"].toObject();
        for (auto arg : entry["args"].toArray())
            server << arg.toString();
        return choice.isChecked() && entry.size() == 2 &&
               entry["command"] == QCoreApplication::applicationFilePath() &&
               server == QStringList{"--mcp", "--compact", "--editor"} &&
               registers("assistLocalClaude", assist::editorClaudeSetup(), "claude mcp add --scope user") &&
               registers("assistLocalCodex", assist::editorCodexSetup(), "codex mcp add");
    });
    expect(!e.assistTab->text().contains("•"), "no agent yet");
    auto project = parsed(ask("inspect_project"));
    expect(e.assistTab->text().contains("•") && e.toast->text().contains("Agent connected"),
           "the builder sees an agent join");
    resourcePackChecks(e);
    auto scene = project["editor"].toObject();
    auto current = [&] { return parsed(ask("inspect_project", {{"summary", true}})); };
    auto outcome = [&] { return current()["editor"].toObject()["last_review"].toObject(); };
    auto initial = project["snapshot_id"].toString();
    expect(!initial.isEmpty() && current()["snapshot_id"] == initial && outcome().empty(),
           "stable live snapshot without a review history");
    expect(scene["tool"] == e.currentToolName() && scene["block"] == nameOf(e.v->selected) &&
               scene["hotbar"].toArray().size() == 9 &&
               scene["plane"].toObject()["level"].toInt(-1) == e.v->depth(),
           "active block, hotbar, tool and work plane");
    expect(ask("read_region", {{"pixels", Array{Array{10, 10}}}}, true).contains("view_id"),
           "pixels require a viewport");
    expect(project["live"].toBool() && project["blocks"].toInt() == 274 &&
               !project["output_enabled"].toBool() &&
               project["selection"].toArray() == assist::bounds(*e.w.selection),
           "unsaved geometry and selection");
    auto selection = e.w.selection;
    ask("query_selection", {{"area", project["bounds"]}});
    expect(e.w.selection == selection, "query cannot select");
    ask("apply_proposal", {{"proposal_id", "fake"}, {"approve", true}}, true);
    ask("query_selection", {{"select", true}}, true);
    client({"--agent", "--editor", "--output", "disabled.strata"}, true);
    client({"--mcp", "--editor", "--output", "disabled.strata"}, true);
    e.w.begin("in flight");
    expect(ask("inspect_project", {}, true).contains("busy"), "no partial strokes");
    e.w.cancel();

    const Object step{{"op", "replace"}, {"from", "spruce_stairs"}, {"to", "oak_stairs"}, {"linked", true}};
    auto preview = [&] {
        Object args{{"steps", Array{step}}, {"snapshot_id", current()["snapshot_id"]}};
        auto result = parsed(ask("preview_changes", args));
        expect(result["report"].toObject()["replaced"].toInt() == 54 && !review->isHidden() &&
                   e.w.history.size() == 1,
               "pending desktop review");
        auto reopened = e.w;
        reopened.selection.reset();
        const auto plan = result["plan"].toObject();
        expect(plan["steps"].toArray().first().toObject()["area"].toArray() == assist::bounds(*selection) &&
                   assist::preview(reopened, plan).report == result["report"].toObject(),
               "live plan replays without the editor's transient selection");
        return result["proposal_id"].toString();
    };
    auto id = preview();
    auto stale = [&](QString snapshot) {
        auto error = ask("preview_changes", {{"snapshot_id", snapshot}, {"steps", Array{step}}}, true);
        expect(error.contains("snapshot expired"), "reject stale proposals before computing an edit");
    };
    stale("wrong");
    expect(current()["pending_proposal_id"] == id, "bad snapshot leaves a valid draft alone");
    auto before = e.w.revision;
    Connection agent(server), full({"--mcp", "--editor"});
    for (auto connection : {&agent, &full}) {
        const auto tools = compact(connection->send("tools/list"));
        expect(tools.contains("inspect_project") && !tools.contains("apply_proposal"), "no write tools");
        expect(connection->call("read_region", {{"proposal_id", id}}).contains("Start with inspect_project"),
               "an agent looks at the project first");
        expect(connection->call("inspect_project", {{"summary", true}}).contains(id) &&
                   connection->call("inspect_project", {{"proposal_id", id}}).contains("oak_stairs") &&
                   connection->call("apply_proposal", {{"proposal_id", id}, {"approve", true}}) ==
                       "Unknown tool" &&
                   e.w.revision == before,
               "same draft across CLI and MCP without write access");
    }
    expect(full.call("query_selection", {{"proposal_id", id}}).contains("oak_stairs"), "complete tool set");
    respond(e, false);
    expect(e.w.revision == before && outcome() == Object{{"proposal_id", id}, {"outcome", "not_applied"}} &&
               current()["snapshot_id"] == initial,
           "discard leaves unsaved work alone");
    ask("inspect_project", {{"proposal_id", id}}, true);
    id = preview();
    e.setSelection(e.w.bounds());
    expect(review->isHidden(), "selection expires review");
    e.setSelection(selection);
    expect(review->isHidden() && ask("inspect_project", {{"proposal_id", id}}, true).contains("expired"),
           "restoring a selection does not revive an expired review");
    expect(current()["snapshot_id"] != initial &&
               outcome() == Object{{"proposal_id", id}, {"outcome", "expired"}},
           "agent can distinguish expiry from discard");
    stale(initial);
    auto snapshot = current()["snapshot_id"].toString();
    id = preview();
    respond(e, true);
    auto applied = outcome();
    expect(applied["proposal_id"] == id && applied["outcome"] == "applied" &&
               applied["current_revision"].toBool() && applied["revised"] == false &&
               applied["replaced"].toInt() == 54 && applied["steps"].toInt() == 1,
           "agent sees exact accepted counts and matching revision");
    stale(snapshot);
    expect(e.w.history.size() == 2 && e.w.count == 274 &&
               planMaterials(e.w, e.w.bounds()).blocks["minecraft:oak_stairs"] == 54 &&
               !compareCopies(e.w, e.w.parts.first()).total(),
           "apply once with links");
    e.undo();
    expect(e.w.revision == before && outcome()["current_revision"] == false &&
               e.w.get({-2, 0, 0}) == block("stone") &&
               planMaterials(e.w, e.w.bounds()).blocks["minecraft:spruce_stairs"] == 54,
           "undo just the proposal");
    id = preview();
    respond(e, true, true);
    auto partial = outcome();
    expect(partial["proposal_id"] == id && partial["outcome"] == "applied" &&
               partial["current_revision"].toBool() && partial["revised"].toBool() &&
               partial["replaced"].toInt() == 6 && !partial.contains("plan") &&
               planMaterials(e.w, e.w.bounds()).blocks["minecraft:oak_stairs"] == 6,
           "report a builder's actual source-only edit without disclosing the revised plan");
    e.undo();
    allow(e, false);
    expect(ask("inspect_project", {}, true).contains("Let agents connect"), "no agent gets in");
    allow(e, true);
    expect(outcome().isEmpty(), "a new session has no previous review data");
    agent.call("inspect_project", {{"summary", true}});
    preview();
    e.load(World{});
    expect(review->isHidden() && !e.assistTab->text().contains("•"), "another project starts afresh");
    expect(agent.call("read_region", {{"block", "stone"}}).contains("Start again with inspect_project") &&
               agent.call("inspect_project", {{"summary", true}}).contains("Untitled") &&
               !agent.call("read_region", {{"block", "stone"}}).contains("inspect_project"),
           "an agent follows to another project by looking at it");
}

// Agents get the window that the builder used last, unless the builder keeps them out.
static void windowChecks(Editor &e) {
    const QDir folder(qEnvironmentVariable(folderVariable));
    const auto cottage = loadFile(":/examples/Gabled Cottage.strata");
    auto sessions = [&] { return folder.entryList(QDir::Files, QDir::Time); };
    auto title = [&] { return parsed(ask("inspect_project", {{"summary", true}}))["title"].toString(); };
    e.load(cottage);
    expect(sessions().size() == 1 && title() == "Gabled Cottage", "one session per window");

    // A crash leaves a session that nothing answers, here as the newest.
    QThread::msleep(30);
    const QString leftover = "strata-" + QString(32, 'a');
    expect(QFile(folder.filePath(leftover)).open(QIODevice::WriteOnly), "leftover session");
    expect(sessions().first() == leftover && title() == "Gabled Cottage", "agents pass over a crash");
    e.load(cottage);
    expect(sessions().size() == 1 && !sessions().contains(leftover), "the next session clears it away");

    Connection agent({"--mcp", "--compact", "--editor"});
    const Object summary{{"summary", true}}, roof{{"part", "Roof profile"}};
    expect(agent.call("inspect_project", summary).contains("Gabled Cottage"), "first window");
    QThread::msleep(30);
    Editor other(true);
    other.load(World{});
    expect(sessions().size() == 2 && title() == "Untitled", "newest window");
    expect(agent.call("read_region", roof).contains("spruce_stairs") &&
               agent.call("inspect_project", summary).contains("Untitled") &&
               !agent.call("read_region", roof).contains("spruce_stairs"),
           "an agent stays with one project until it looks again");
    activate(e);
    expect(title() == "Gabled Cottage", "window used last");

    // The choice covers every window, also one in the background and later ones.
    allow(e, false);
    expect(sessions().size() == 1 && ask("inspect_project", {}, true).contains("turned off") &&
               agent.call("read_region", {{"block", "stone"}}).contains("turned off"),
           "a window in the background lets no agent in");
    auto closed = [&](const QString &when) {
        expect(sessions().isEmpty() && ask("inspect_project", {}, true).contains("Let agents connect"),
               "no session " + when);
    };
    activate(other);
    closed("after returning to the other window");
    e.load(cottage);
    other.load(World{});
    closed("for later projects");
    allow(other, true);
    expect(sessions().size() == 1 && title() == "Untitled", "agents can connect again");
    activate(e);
    expect(sessions().size() == 2 && title() == "Gabled Cottage", "in every window");
}

// Optional exercise with a real client. The harness names the folder where that
// client looks for open projects, then waits for the first line.
static void editorFixture(Editor &e) {
    e.load(loadFile(":/examples/Gabled Cottage.strata"));
    e.apply("Unsaved work", [&] { e.w.put({-2, 0, 0}, block("stone")); });
    const auto revision = e.w.revision;
    auto review = e.assistPanel->findChild<QPushButton *>("assistLocalReview");
    QEventLoop loop;
    QTimer poll;
    QObject::connect(&poll, &QTimer::timeout, &loop, [&] {
        if (!review->isHidden())
            loop.quit();
    });
    poll.start(50);
    QTimer::singleShot(15000, &loop, &QEventLoop::quit);
    std::cout << "ready" << std::endl;
    loop.exec();
    expect(!review->isHidden() && e.w.revision == revision && e.w.history.size() == 1,
           "client submitted a review only");
    respond(e, true);
    expect(e.w.count == 274 && e.w.get({-2, 0, 0}) == block("stone") &&
               planMaterials(e.w, e.w.bounds()).blocks["minecraft:oak_stairs"] == 54 &&
               !compareCopies(e.w, e.w.parts.first()).total(),
           "client proposal preserves unsaved work and links");
}

int liveAgentChecks(bool fixture) {
    // Some CI sandboxes disallow local sockets altogether. Distinguish that
    // environment from failures of the editor bridge itself.
    QLocalServer probe;
    if (!probe.listen("strata-probe-" + QUuid::createUuid().toString(QUuid::Id128))) {
        qWarning() << "Local sockets unavailable:" << probe.errorString();
        return 77;
    }
    probe.close();
    try {
        // Keep these windows, and any the builder has open, apart.
        QTemporaryDir sessions;
        if (!fixture)
            expect(sessions.isValid() && qputenv(folderVariable, sessions.path().toLocal8Bit()),
                   "temporary session folder");
        Editor editor(true);
        if (fixture)
            editorFixture(editor);
        else {
            liveAgentChecks(editor);
            windowChecks(editor);
        }
        return 0;
    } catch (const std::exception &error) {
        qCritical("%s", error.what());
        return 1;
    }
}
