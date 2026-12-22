#include "assistlive.h"
#include "assistread.h"
#include "editor.h"
#include "metadata.h"
#include <QLocalSocket>
#include <QStandardPaths>

namespace assist {
namespace {
using Object = QJsonObject;
constexpr int maxReply = 16 * 1024 * 1024;
constexpr int timeout = 60000;
constexpr auto setting = "agents";
const QStringList editorFlags{"--mcp", "--compact", "--editor"};

// Builders paste these commands into PowerShell on Windows and a POSIX shell
// elsewhere. PowerShell drops a bare -- when a client was installed as a script.
#ifdef Q_OS_WIN
constexpr auto endOfOptions = " '--' ";
QString quotedBinary() {
    auto path = QDir::toNativeSeparators(QCoreApplication::applicationFilePath());
    return "'" + path.replace("'", "''") + "'";
}
#else
constexpr auto endOfOptions = " -- ";
QString quotedBinary() {
    auto path = QCoreApplication::applicationFilePath();
    return "'" + path.replace("'", "'\\''") + "'";
}
#endif

QByteArray message(const Object &object) {
    return QJsonDocument(object).toJson(QJsonDocument::Compact) + '\n';
}
bool listening(const QString &session) {
    QLocalSocket socket;
    socket.connectToServer(session);
    return socket.waitForConnected(3000);
}

// Tests use a folder of their own.
constexpr auto folderVariable = "STRATA_SHARING_DIR";
QDir sessionFolder() {
    const auto path = qEnvironmentVariable(folderVariable);
    return QDir(path.isEmpty()
                    ? QStandardPaths::writableLocation(QStandardPaths::AppLocalDataLocation) + "/sharing"
                    : path);
}
// The window used last comes first.
QStringList sessions() {
    return sessionFolder().entryList({"strata-*"}, QDir::Files, QDir::Time);
}
bool sameRevision(const World &a, const World &b) {
    return a.serial == b.serial && a.revision == b.revision && a.selection == b.selection &&
           a.title == b.title && a.dataVersion == b.dataVersion && a.author == b.author &&
           a.description == b.description;
}
QByteArray cameraState(const View &v) {
    QByteArray data;
    QDataStream out(&data, QIODevice::WriteOnly);
    out << v.size() << v.devicePixelRatioF() << v.freeCam << v.ortho << v.fieldOfView << v.distance
        << v.target.x << v.target.y << v.target.z << v.pitch << v.yaw << v.planeAxis << v.depth() << v.cut
        << v.planeOrigin.y << v.showTerrain << v.night << v.assets.generation;
    return data;
}
} // namespace

Object editorMcpConfig() {
    Object server{{"command", QCoreApplication::applicationFilePath()},
                  {"args", QJsonArray::fromStringList(editorFlags)}};
    return {{"mcpServers", Object{{"strata", server}}}};
}
QString editorCodexSetup() {
    return "codex mcp add strata_editor" + (endOfOptions + quotedBinary()) + " " + editorFlags.join(' ');
}
QString editorClaudeSetup() {
    // User scope makes the editor available in every folder.
    return "claude mcp add --scope user strata_editor" + (endOfOptions + quotedBinary()) + " " +
           editorFlags.join(' ');
}

LocalAgent::LocalAgent(Editor &e, QObject *parent) : QObject(parent), editor(e) {
    session.live = true;
    session.editorAssets = &editor.assets;
    session.editorView = [this](const Object &args) { return view(args); };
    listener.setSocketOptions(QLocalServer::UserAccessOption);
    listener.setMaxPendingConnections(8);
    editor.installEventFilter(this);
    connect(&listener, &QLocalServer::newConnection, this, [this] {
        while (auto client = listener.nextPendingConnection())
            connectClient(client);
    });
}
LocalAgent::~LocalAgent() {
    stop();
}
bool LocalAgent::allowed() const {
    // The builder's agents never join a test by mistake.
    if (editor.testing && !qEnvironmentVariableIsSet(folderVariable))
        return false;
    const auto settings = userSettings(editor.testing);
    return settings && settings->value(setting, true).toBool();
}
void LocalAgent::allow(bool on) {
    const auto settings = userSettings(editor.testing);
    if (settings) {
        settings->setValue(setting, on);
        settings->sync();
    }
    if (!settings || settings->status() != QSettings::NoError)
        fail("Could not save this setting.");
    on ? start() : stop();
}
void LocalAgent::start() {
    if (active() || !allowed())
        return;
    // Only this account can use the socket. A random name keeps another account
    // from taking its place.
    if (!listener.listen("strata-" + QUuid::createUuid().toString(QUuid::Id128)))
        fail("Could not open a local connection. " + listener.errorString());
    auto failed = qScopeGuard([this] { stop(); });
    window.invalidate();
    announce();
    failed.dismiss();
}
void LocalAgent::announce() {
    const auto folder = sessionFolder();
    folder.mkpath(".");
    // Nothing answers the sessions that a crash leaves behind.
    for (const auto &session : sessions())
        if (!listening(session))
            QFile::remove(folder.filePath(session));
    QFile file(folder.filePath(listener.serverName()));
    if (!file.open(QIODevice::WriteOnly))
        fail("Cannot write to " + QDir::toNativeSeparators(folder.path()) + ". " + file.errorString());
    announcement = file.fileName();
}
void LocalAgent::follow() {
    // Another window may have changed the setting.
    if (active() == allowed())
        return;
    try {
        active() ? stop() : start();
    } catch (const std::exception &) {
        return; // The Local agent dialog shows the reason.
    }
    if (changed)
        changed();
}
bool LocalAgent::eventFilter(QObject *object, QEvent *event) {
    if (event->type() == QEvent::WindowActivate) {
        follow();
        // With several windows open, agents get the one used last.
        QFile file(announcement);
        if (active() && file.open(QIODevice::ReadWrite | QIODevice::ExistingOnly))
            file.setFileTime(QDateTime::currentDateTimeUtc(), QFileDevice::FileModificationTime);
    }
    return QObject::eventFilter(object, event);
}
void LocalAgent::stop() {
    if (!announcement.isEmpty())
        QFile::remove(std::exchange(announcement, {}));
    joined = false;
    viewId.clear();
    session.snapshotId.clear();
    lastReview = {};
    reviewId.clear();
    listener.close();
    for (auto client : std::as_const(clients)) {
        client->disconnect(this);
        client->abort();
        client->deleteLater();
    }
    clients.clear();
    session.clearDraft();
    session.world = World{};
}
void LocalAgent::expireSnapshot() {
    if (session.draft && session.reviewed)
        lastReview = {{"proposal_id", session.proposalId}, {"outcome", "expired"}};
    session.clearDraft();
    session.snapshotId.clear();
    viewId.clear();
}
void LocalAgent::sync() {
    const auto &w = editor.w;
    auto modal = QApplication::activeModalWidget();
    if (w.active || editor.play.active() || !reviewId.isEmpty() ||
        (modal && modal->objectName() != "assistLocal"))
        fail("Editor busy. Finish the current stroke, dialog or Play session and retry.");
    const auto &old = session.world;
    if (!session.snapshotId.isEmpty() && sameRevision(old, w) && old.chunks == w.chunks &&
        old.extensions == w.extensions && old.parts == w.parts && old.intent == w.intent &&
        old.entities == w.entities)
        return;
    expireSnapshot();
    session.world = metadata::snapshot(w);
    session.world.selection = w.selection;
    session.world.serial = w.serial;
    session.world.revision = w.revision;
    session.snapshotId = metadata::uid();
}

Object LocalAgent::view(const Object &args) {
    auto &v = *editor.v;
    if (args.isEmpty()) {
        QJsonArray palette;
        for (auto id : std::as_const(editor.hotbar->items))
            palette.append(nameOf(id));
        Object plane{{"axis", QString("xyz").mid(v.planeAxis, 1)}, {"level", v.depth()}};
        Object state{{"tool", editor.currentToolName()},
                     {"block", nameOf(v.selected)},
                     {"hotbar", palette},
                     {"plane", plane},
                     {"night", v.night},
                     {"terrain_visible", v.showTerrain}};
        if (v.cut)
            state["cut_y"] = v.planeOrigin.y;
        if (!lastReview.isEmpty()) {
            auto result = lastReview;
            if (result["outcome"] == "applied")
                result["current_revision"] = reviewRevision == editor.w.revision;
            state["last_review"] = result;
        }
        return state;
    }
    if (!v.isVisible() || !v.isValid() || v.dragging)
        fail("The 3D viewport is unavailable. Use render_view without viewport for a model view.");
    if (args.value("viewport").toBool()) {
        // Use the existing clean 3D framebuffer. This excludes Qt widgets,
        // overlays, the OS desktop and other applications.
        auto image = v.renderImage();
        if (image.width() > 1280 || image.height() > 900)
            image = image.scaled(1280, 900, Qt::KeepAspectRatio, Qt::SmoothTransformation);
        Object result{{"viewport", true}};
        attachImage(result, image);
        imageSize = image.size();
        camera = cameraState(v);
        viewId = QUuid::createUuid().toString(QUuid::Id128);
        result["view_id"] = viewId;
        return result;
    }
    if (viewId.isEmpty() || args["view_id"] != viewId || camera != cameraState(v))
        fail("The editor view changed or expired. Request render_view with viewport=true again.");
    QJsonArray cells;
    for (auto item : args["pixels"].toArray()) {
        const auto pixel = item.toArray();
        int x = pixel.at(0).toInt(), y = pixel.at(1).toInt();
        if (x >= imageSize.width() || y >= imageSize.height())
            fail(QString("Pixel outside the %1×%2 viewport PNG.")
                     .arg(imageSize.width())
                     .arg(imageSize.height()));
        // The image may be scaled and the framebuffer may be HiDPI. The
        // native ray picker uses logical widget coordinates and pixel centers.
        QPoint screen(int((x + .5) * v.width() / imageSize.width()),
                      int((y + .5) * v.height() / imageSize.height()));
        auto hit = v.trace(screen);
        Object result;
        if (hit.found) {
            Object query{{"points", QJsonArray{point(hit.p)}}, {"design_only", !v.showTerrain}};
            result = readRegion(session.world, {}, query)["cells"].toArray().first().toObject();
            result["normal"] = point(hit.n);
        } else if (hit.valid)
            result["plane"] = point(hit.p);
        result["pixel"] = pixel;
        cells.append(result);
    }
    return {{"cells", cells}};
}
void LocalAgent::invalidateIfChanged() {
    if (!session.snapshotId.isEmpty() && !sameRevision(session.world, editor.w))
        expireSnapshot();
}
bool LocalAgent::ready() const {
    return active() && session.reviewed && session.draft && sameRevision(session.world, editor.w);
}
Object LocalAgent::takeProposal() {
    sync();
    if (!ready())
        fail("This proposal expired. Ask the agent to preview the current project again.");
    auto plan = session.draft->plan;
    reviewId = session.proposalId;
    session.clearDraft();
    return plan;
}
void LocalAgent::finishReview(const Preview *applied, bool revised) {
    if (reviewId.isEmpty())
        return;
    // Report what the builder actually accepted, including a partial or
    // refined proposal. Keep neither the draft nor any private review text.
    lastReview = {{"proposal_id", reviewId}, {"outcome", applied ? "applied" : "not_applied"}};
    reviewId.clear();
    if (!applied)
        return;
    reviewRevision = editor.w.revision;
    lastReview["revised"] = revised;
    lastReview["steps"] = applied->plan["steps"].toArray().size();
    for (auto k : {"added", "removed", "replaced", "blocks"})
        lastReview[k] = applied->report[k];
    if (applied->report.contains("data_only"))
        lastReview["data_only"] = applied->report["data_only"];
}
void LocalAgent::connectClient(QLocalSocket *client) {
    if (!active() || clients.size() >= 8) {
        client->abort();
        client->deleteLater();
        return;
    }
    client->setReadBufferSize(maxRequest + 1);
    clients.insert(client);
    connect(client, &QLocalSocket::disconnected, this, [this, client] {
        clients.remove(client);
        client->deleteLater();
    });
    connect(client, &QLocalSocket::readyRead, this, [this, client] { receive(client); });
    QTimer::singleShot(timeout, client, &QLocalSocket::abort);
    receive(client);
}
void LocalAgent::receive(QLocalSocket *client) {
    if (!active() || client->property("replied").toBool())
        return;
    if (!client->canReadLine()) {
        if (client->bytesAvailable() > maxRequest)
            client->abort();
        return;
    }
    client->setProperty("replied", true);
    QByteArray reply;
    auto previous = session.proposalId;
    bool before = session.reviewed, first = false;
    try {
        auto body = client->readLine(maxRequest + 1);
        auto request = QJsonDocument::fromJson(body).object();
        if (!body.endsWith('\n') || !request.value("arguments").isObject())
            fail("Invalid local session request.");
        if (!allowed())
            fail("The builder turned off Let agents connect under Plan → Local agent in Strata.");
        if (!window.isValid() || window.elapsed() >= 1000) {
            window.start();
            calls = 0;
        }
        if (++calls > 120)
            fail("Too many tool calls. Retry in a second.");
        sync();
        const auto result =
            session.call(request.value("name").toString(), request.value("arguments").toObject());
        reply = message({{"result", result}});
        if (reply.size() > maxReply)
            fail("Result exceeds 16 MiB. Choose a smaller region.");
        first = !std::exchange(joined, true);
        if (first)
            editor.notify("Agent connected   ·   You review every change");
    } catch (const std::exception &ex) {
        reply = message({{"error", QString::fromUtf8(ex.what())}});
    }
    client->write(reply);
    client->disconnectFromServer();
    if (changed && (first || previous != session.proposalId || before != session.reviewed))
        changed();
}

QString openSession() {
    for (const auto &session : sessions())
        if (listening(session))
            return session;
    fail("Strata has no project open to agents. Ask the builder to open Strata and to check that Let agents "
         "connect is on under Plan → Local agent.");
}
Object callLive(const QString &session, const QString &name, const Object &args) {
    if (toolInfo(name, true).isEmpty())
        fail("Unknown or unavailable tool. Only the builder can apply a live proposal.");
    const auto bytes = message({{"name", name}, {"arguments", args}});
    if (bytes.size() > maxRequest)
        fail("Request exceeds one MiB.");
    QLocalSocket socket;
    socket.setReadBufferSize(maxReply + 1);
    socket.connectToServer(session);
    if (!socket.waitForConnected(3000))
        fail("This project is no longer open. The builder may have switched projects or closed Strata. "
             "Start again with inspect_project.");
    if (socket.write(bytes) != bytes.size())
        fail("Could not send this request to Strata.");
    QElapsedTimer timer;
    timer.start();
    while (!socket.canReadLine() && socket.bytesAvailable() <= maxReply && timer.elapsed() < timeout) {
        if (!socket.waitForReadyRead(qMax(1, timeout - int(timer.elapsed()))))
            break;
    }
    if (!socket.canReadLine() || socket.bytesAvailable() > maxReply)
        fail("Local editor did not return a complete response. Check the session and inspect before "
             "retrying.");
    auto response = QJsonDocument::fromJson(socket.readLine()).object();
    if (!response.value("result").isObject())
        fail(response.value("error").toString("Invalid local response."));
    return response.value("result").toObject();
}
} // namespace assist
