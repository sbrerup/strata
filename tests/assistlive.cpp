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
// Let the desktop event loop serve a real second process over its local socket.
QByteArray client(QStringList args, QByteArray input = {}, bool refused = false) {
    QEventLoop loop;
    QProcess process;
    QTimer watchdog;
    watchdog.setSingleShot(true);
    QObject::connect(&process, &QProcess::finished, &loop, &QEventLoop::quit);
    QObject::connect(&watchdog, &QTimer::timeout, &process, &QProcess::kill);
    process.start(QCoreApplication::applicationFilePath(), args);
    expect(process.waitForStarted(2000), "client startup");
    if (!input.isEmpty())
        process.write(input);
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
} // namespace

void liveViewportChecks(Editor &e) {
    // Called with the OpenGL cottage visible in the graphics walkthrough.
    assist::LocalAgent bridge(e, nullptr);
    bridge.start();
    const auto camera = e.v->target;
    const auto selection = e.w.selection;
    QTemporaryDir tmp;
    expect(tmp.isValid(), "temporary image folder");
    const auto output = tmp.filePath("model.png");
    const auto data =
        client({"--agent", "--live", bridge.code(), "render_view", R"({"viewport":true})", "--png", output});
    const auto report = QJsonDocument::fromJson(data).object();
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
        Object args{{"pixels", points}, {"view_id", id}};
        return client({"--agent", "--live", bridge.code(), "read_region", QString::fromUtf8(compact(args))},
                      {}, invalid);
    };
    auto hits = QJsonDocument::fromJson(pick(pixels)).object()["cells"].toArray();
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

static void resourcePackChecks(Editor &e, const QString &key) {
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
        auto data = client({"--agent", "--live", key, "render_view", QString::fromUtf8(compact(query))});
        auto cells = QJsonDocument::fromJson(data).object()["cells"].toArray();
        expect(cells.size() == 2 && cells.first().toObject()["state"] == "stone", "pack surface");
        return !cells.last().toObject().contains("at");
    };
    expect(!holes(), "solid stone before switching packs");
    e.assets.setPack(pack);
    auto output = tmp.filePath("stone.png");
    auto report =
        client({"--agent", "--live", key, "render_view", QString::fromUtf8(compact(args)), "--png", output});
    QImage image(output);
    auto cyan = image.pixelColor(250, 320);
    expect(cyan.red() < 5 && cyan.green() > 150 && cyan.blue() > 150 &&
               image.pixel(420, 320) == image.pixel(0, 0) && !report.contains(pack.toUtf8()) && holes(),
           "live image and pixel query honor the editor's resource pack");
    e.assets.setPack({});
    expect(!holes(), "solid stone after reverting the pack");
}

static void liveAgentChecks(Editor &e) {
    e.load(loadFile(":/examples/Gabled Cottage.strata"));
    e.setSelection(e.w.parts.constFirst().source);
    e.apply("Unsaved work", [&] { e.w.put({-2, 0, 0}, block("stone")); });
    auto panel = e.assistPanel;
    panel->open();
    auto review = panel->findChild<QPushButton *>("assistLocalReview");
    expect(review && review->isHidden(), "off by default");
    QString key, invitation, superseded;
    QStringList savedConfig;
    auto toggle = [&](bool start) {
        bool seen = false;
        QString reason;
        QTimer::singleShot(0, panel, [&] {
            auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
            if (!d)
                return;
            auto command = d->findChild<QLineEdit *>("assistLocalCommand");
            auto change = d->findChild<QPushButton *>("assistLocalToggle");
            auto pair = d->findChild<QPushButton *>("assistLocalPair");
            auto claude = d->findChild<QPushButton *>("assistLocalClaude");
            auto codex = d->findChild<QPushButton *>("assistLocalCodex");
            auto config = d->findChild<QPushButton *>("assistLocalMcp");
            if (command && change && pair && config && claude && codex && pair->isEnabled() != start &&
                command->text().isEmpty() == start) {
#ifdef Q_OS_WIN
                const QString separator = " '--' '";
#else
                const QString separator = " -- '";
#endif
                auto registers = [&](QPushButton *button, const QString &expected, const QString &client) {
                    button->click();
                    const auto setup = QApplication::clipboard()->text();
                    return setup == expected && setup.startsWith(client + " strata_editor" + separator) &&
                           setup.endsWith(" --mcp --compact --editor") && !setup.contains("--live");
                };
                const bool setups =
                    registers(claude, assist::editorClaudeSetup(), "claude mcp add --scope user") &&
                    registers(codex, assist::editorCodexSetup(), "codex mcp add");
                config->click();
                auto body = QJsonDocument::fromJson(QApplication::clipboard()->text().toUtf8()).object();
                auto server = body["mcpServers"].toObject()["strata"].toObject();
                const auto args = server["args"].toArray().toVariantList();
                savedConfig.clear();
                for (auto arg : args)
                    savedConfig << arg.toString();
                change->click();
                reason = d->findChild<QLabel *>("assistLocalStatus")->text();
                seen = pair->isEnabled() == start && setups &&
                       savedConfig == QStringList{"--mcp", "--compact", "--editor"} && server.size() == 2 &&
                       server["command"] == QCoreApplication::applicationFilePath();
                if (start) {
                    key = command->text().section("--live ", 1).section(' ', 0, 0);
                    pair->click();
                    superseded = QApplication::clipboard()->text();
                    pair->click();
                    invitation = QApplication::clipboard()->text();
                    seen = seen && invitation.size() == 65 && !invitation.contains(key) &&
                           superseded != invitation;
                } else
                    seen = seen && command->text().isEmpty();
            }
            d->accept();
        });
        panel->localAgent();
        expect(seen && key.size() == 32, "sharing toggle and private code. " + reason);
    };
    toggle(true);
    resourcePackChecks(e, key);
    auto call = [&](QString name, Object args = {}, bool refused = false) {
        return client({"--agent", "--live", key, name, QString::fromUtf8(compact(args))}, {}, refused);
    };
    auto project = QJsonDocument::fromJson(call("inspect_project")).object();
    auto scene = project["editor"].toObject();
    auto current = [&] {
        return QJsonDocument::fromJson(call("inspect_project", {{"summary", true}})).object();
    };
    auto outcome = [&] { return current()["editor"].toObject()["last_review"].toObject(); };
    auto initial = project["snapshot_id"].toString();
    expect(!initial.isEmpty() && initial != key && current()["snapshot_id"] == initial && outcome().empty(),
           "stable live snapshot without a review history");
    expect(scene["tool"] == e.currentToolName() && scene["block"] == nameOf(e.v->selected) &&
               scene["hotbar"].toArray().size() == 9 &&
               scene["plane"].toObject()["level"].toInt(-1) == e.v->depth(),
           "active block, hotbar, tool and work plane");
    expect(call("read_region", {{"pixels", Array{Array{10, 10}}}}, true).contains("view_id"),
           "pixels require a viewport");
    expect(project["live"].toBool() && project["blocks"].toInt() == 274 &&
               !project["output_enabled"].toBool() &&
               project["selection"].toArray() == assist::bounds(*e.w.selection),
           "unsaved geometry and selection");
    auto selection = e.w.selection;
    call("query_selection", {{"area", project["bounds"]}});
    expect(e.w.selection == selection, "query cannot select");
    call("apply_proposal", {{"proposal_id", "fake"}, {"approve", true}}, true);
    call("query_selection", {{"select", true}}, true);
    client({"--agent", "--live", key, "--output", "disabled.strata"}, {}, true);
    client({"--mcp", "--live", key, "--output", "disabled.strata"}, {}, true);
    e.w.begin("in flight");
    expect(call("inspect_project", {}, true).contains("busy"), "no partial strokes");
    e.w.cancel();

    const Object step{{"op", "replace"}, {"from", "spruce_stairs"}, {"to", "oak_stairs"}, {"linked", true}};
    auto preview = [&] {
        Object args{{"steps", Array{step}}, {"snapshot_id", current()["snapshot_id"]}};
        auto result = QJsonDocument::fromJson(call("preview_changes", args)).object();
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
        auto error = call("preview_changes", {{"snapshot_id", snapshot}, {"steps", Array{step}}}, true);
        expect(error.contains("snapshot expired"), "reject stale proposals before computing an edit");
    };
    stale("wrong");
    expect(current()["pending_proposal_id"] == id, "bad snapshot leaves a valid draft alone");
    auto before = e.w.revision;
    Object meta{{"io.modelcontextprotocol/protocolVersion", "2026-07-28"},
                {"io.modelcontextprotocol/clientCapabilities", Object{}}};
    auto rpc = [&](QString method, Object params) {
        params["_meta"] = meta;
        return compact({{"jsonrpc", "2.0"}, {"method", method}, {"id", 1}, {"params", params}}) + '\n';
    };
    auto responses =
        client(
            {"--mcp", "--live", key},
            rpc("tools/list", {}) +
                rpc("tools/call", {{"name", "query_selection"}, {"arguments", Object{{"proposal_id", id}}}}) +
                rpc("tools/call", {{"name", "apply_proposal"},
                                   {"arguments", Object{{"proposal_id", id}, {"approve", true}}}}))
            .split('\n');
    expect(responses.size() == 4 && !responses.at(0).contains("apply_proposal") &&
               responses.at(1).contains("oak_stairs") && responses.at(2).contains("Unknown tool") &&
               e.w.revision == before,
           "same draft across CLI and MCP without write access");
    auto pair = [&](const QString &code) {
        return rpc("tools/call", {{"name", "connect_editor"}, {"arguments", Object{{"pairing_code", code}}}});
    };
    auto inspect =
        rpc("tools/call", {{"name", "inspect_project"}, {"arguments", Object{{"proposal_id", id}}}});
    const auto paired = client(savedConfig, rpc("tools/list", {}) + inspect + pair(superseded) +
                                                pair(invitation) + inspect + pair(invitation) + inspect);
    auto replies = paired.split('\n');
    expect(!paired.contains(key.toUtf8()) && !paired.contains(invitation.toUtf8()) &&
               !paired.contains(superseded.toUtf8()) && !paired.contains("apply_proposal"),
           "reusable MCP replies contain no credentials or write tools");
    expect(replies.size() == 8 && replies[0].contains("connect_editor") &&
               replies[1].contains("connect_editor first") && replies[2].contains("expired") &&
               replies[3].contains("pending_proposal_id") && replies[3].contains(id.toUtf8()) &&
               replies[4].contains("oak_stairs") && replies[5].contains("already used") &&
               replies[6].contains("connect_editor first") && e.w.revision == before,
           "persistent configuration, one-use pairing and failed reconnect clears old access");
    expect(client(savedConfig, pair(invitation)).contains("already used"),
           "cannot replay from another client");
    auto respond = [&](bool apply, bool sourceOnly = false) {
        bool seen = false;
        QTimer::singleShot(0, panel, [&] {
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
    };
    respond(false);
    expect(e.w.revision == before && outcome() == Object{{"proposal_id", id}, {"outcome", "not_applied"}} &&
               current()["snapshot_id"] == initial,
           "discard leaves unsaved work alone");
    call("inspect_project", {{"proposal_id", id}}, true);
    id = preview();
    e.setSelection(e.w.bounds());
    expect(review->isHidden(), "selection expires review");
    e.setSelection(selection);
    expect(review->isHidden() && call("inspect_project", {{"proposal_id", id}}, true).contains("expired"),
           "restoring a selection does not revive an expired review");
    expect(current()["snapshot_id"] != initial &&
               outcome() == Object{{"proposal_id", id}, {"outcome", "expired"}},
           "agent can distinguish expiry from discard");
    stale(initial);
    auto snapshot = current()["snapshot_id"].toString();
    id = preview();
    respond(true);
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
    respond(true, true);
    auto partial = outcome();
    expect(partial["proposal_id"] == id && partial["outcome"] == "applied" &&
               partial["current_revision"].toBool() && partial["revised"].toBool() &&
               partial["replaced"].toInt() == 6 && !partial.contains("plan") &&
               planMaterials(e.w, e.w.bounds()).blocks["minecraft:oak_stairs"] == 6,
           "report a builder's actual source-only edit without disclosing the revised plan");
    e.undo();
    toggle(false);
    call("inspect_project", {}, true);
    auto old = key;
    toggle(true);
    expect(old != key && outcome().isEmpty(), "fresh session with no previous review data");
    client({"--agent", "--live", old, "inspect_project"}, {}, true);
    e.load(World{});
    call("inspect_project", {}, true);
    expect(client(savedConfig, pair(invitation)).contains("No active"),
           "new document revokes unused invitations");
    expect(review->isHidden(), "switching documents stops sharing");
}

// Optional real-client exercise. Share only this synthetic unsaved document
// over a local socket. The harness reads the invitation from its child pipe.
static void editorFixture(Editor &e) {
    e.load(loadFile(":/examples/Gabled Cottage.strata"));
    e.apply("Unsaved work", [&] { e.w.put({-2, 0, 0}, block("stone")); });
    const auto revision = e.w.revision;
    assist::LocalAgent agent(e, nullptr);
    agent.start();
    QEventLoop loop;
    agent.changed = [&] {
        if (agent.ready())
            QTimer::singleShot(50, &loop, &QEventLoop::quit);
    };
    QTimer::singleShot(15000, &loop, &QEventLoop::quit);
    std::cout << agent.invite().toStdString() << std::endl;
    loop.exec();
    expect(agent.ready() && e.w.revision == revision && e.w.history.size() == 1,
           "client submitted a review only");
    const auto draft = assist::preview(e.w, agent.takeProposal());
    expect(draft.report["replaced"].toInt() == 54 && draft.model.count == 274 &&
               draft.model.get({-2, 0, 0}) == block("stone") &&
               !compareCopies(draft.model, draft.model.parts.first()).total(),
           "client preview preserves unsaved work and links");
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
        Editor editor(true);
        if (fixture)
            editorFixture(editor);
        else
            liveAgentChecks(editor);
        return 0;
    } catch (const std::exception &error) {
        qCritical("%s", error.what());
        return 1;
    }
}
