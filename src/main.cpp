#include "editor.h"
#include "assistagent.h"
#include "assistpanel.h"
#include "layers.h"
#ifdef Q_OS_WIN
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#include <fcntl.h>
#include <io.h>
#endif
int checks(QString, QString);
int stateOracle();
int guiChecks(Editor &);
int editorChecks();
int liveAgentChecks(bool fixture);
int codexChecks(const QString &fixture, const QString &node);
int recoveryFixture(const QString &folder);
#ifdef Q_OS_WIN
static void prepareWindows(bool commands, bool offscreen) {
    if (commands) {
        // Exchange the same bytes as other systems, without newline or Ctrl+Z handling.
        _setmode(_fileno(stdin), _O_BINARY);
        _setmode(_fileno(stdout), _O_BINARY);
    } else {
        // One program serves terminals and the desktop. Windows 11 opens no console
        // for a desktop launch (strata.manifest). Close the one older versions open.
        DWORD attached[2];
        if (GetConsoleProcessList(attached, 2) == 1)
            FreeConsole();
    }
    // Without a console, Qt sends messages to a debugger even if stderr is redirected.
    if (GetFileType(GetStdHandle(STD_ERROR_HANDLE)) != FILE_TYPE_UNKNOWN)
        qputenv("QT_FORCE_STDERR_LOGGING", "1");
    // Qt's offscreen platform has no fonts of its own on Windows.
    if (offscreen && !qEnvironmentVariableIsSet("QT_QPA_FONTDIR"))
        qputenv("QT_QPA_FONTDIR", qgetenv("WINDIR") + "\\Fonts");
}
#endif
int main(int argc, char **argv) {
    const bool mcp = argc > 1 && QByteArray(argv[1]) == "--mcp";
    const bool help = argc > 1 && QByteArrayView(argv[1]) == "--help";
    const bool agent = help || (argc > 1 && QByteArrayView(argv[1]) == "--agent");
#ifdef Q_OS_WIN
    prepareWindows(mcp || agent,
                   mcp || agent || qgetenv("QT_QPA_PLATFORM") == "offscreen" ||
                       std::any_of(argv + 1, argv + argc,
                                   [](const char *arg) { return QByteArrayView(arg) == "offscreen"; }));
#endif
    // Text commands, including the live client, need neither a GUI platform
    // plugin nor font/style initialization. Rendering or picking model views
    // can require Qt fonts for text on signs and other furnishings.
    const bool topics =
        help || (argc > 2 && (QByteArrayView(argv[2]) == "help" || QByteArrayView(argv[2]) == "--help"));
    if (agent && (topics || std::none_of(argv + 2, argv + argc, [](const char *arg) {
                      return QByteArrayView(arg) == "--png" || QByteArrayView(arg) == "render_view" ||
                             QByteArrayView(arg) == "export";
                  }))) {
        QCoreApplication app(argc, argv);
        app.setApplicationName("Strata");
        app.setOrganizationName("Strata");
        return runAssistAgent(app.arguments());
    }
    if (mcp || agent) {
        qputenv("QT_QPA_PLATFORM", "offscreen");
        qputenv("QT_QPA_PLATFORMTHEME", "none");
    }
    QSurfaceFormat fmt;
    fmt.setRenderableType(QSurfaceFormat::OpenGL);
    fmt.setVersion(3, 3);
    fmt.setProfile(QSurfaceFormat::CoreProfile);
    fmt.setSamples(4);
    fmt.setDepthBufferSize(24);
    QSurfaceFormat::setDefaultFormat(fmt);
    QApplication app(argc, argv);
    app.setApplicationName("Strata");
    app.setOrganizationName("Strata");
    auto args = app.arguments();
    if (mcp)
        return runAssistMcp(args);
    if (agent)
        return runAssistAgent(args);
    if (args.value(1) == "--test")
        return checks(args.value(2), args.value(3));
    if (args.value(1) == "--test-states")
        return stateOracle();
    app.setStyle("Fusion");
    auto pal = app.palette();
    pal.setColor(QPalette::Window, QColor("#1b1e24"));
    pal.setColor(QPalette::WindowText, Qt::white);
    pal.setColor(QPalette::Text, Qt::white);
    pal.setColor(QPalette::Base, QColor("#181b20"));
    pal.setColor(QPalette::PlaceholderText, QColor("#929fb0"));
    pal.setColor(QPalette::Button, QColor("#282c34"));
    pal.setColor(QPalette::ButtonText, Qt::white);
    pal.setColor(QPalette::Highlight, QColor("#286653"));
    app.setPalette(pal);
    app.setStyleSheet(style());
    if (args.value(1) == "--test-editor")
        return editorChecks();
    if (args.value(1) == "--test-live")
        return liveAgentChecks(args.value(2) == "--fixture");
    if (args.value(1) == "--test-codex")
        return codexChecks(args.value(2), args.value(3));
    if (args.value(1) == "--test-recovery")
        return recoveryFixture(args.value(2));
    bool snapshot = args.value(1) == "--snapshot";
    QString plan;
    Editor e(snapshot);
    if (snapshot) {
        e.setAttribute(Qt::WA_DontShowOnScreen);
        if (args.size() > 3)
            e.resize(args[2].toInt(), args[3].toInt());
    } else if (args.value(1) == "--review" || args.value(1).endsWith(".plan.json", Qt::CaseInsensitive)) {
        bool explicitFlag = args[1] == "--review";
        plan = args.value(explicitFlag ? 2 : 1);
        auto input = args.value(explicitFlag ? 3 : 2);
        if (args.size() > (explicitFlag ? 4 : 3) || !QFileInfo(plan).isFile() ||
            (!input.isEmpty() && !assist::isBuildPath(input))) {
            qCritical("Usage: strata --review plan.json [input.strata | input.bp | input.litematic]");
            return 1;
        }
        try {
            // Start an unsaved review copy. Ctrl+S will ask for a new filename.
            e.load(input.isEmpty() ? World{} : assist::agentInput(input));
        } catch (const std::exception &error) {
            qCritical("%s", error.what());
            return 1;
        }
    } else if (args.size() > 1)
        e.open(args[1]);
    if (snapshot)
        e.show();
    else
        e.showMaximized();
    QTimer::singleShot(60, &e, [&] {
        if (!e.play.active())
            e.v->initialView();
        e.arrange();
        e.v->setFocus();
        if (!plan.isEmpty())
            e.assistPanel->reviewFile(plan);
        else if (e.recovery)
            e.recovery->offer();
    });
    if (snapshot)
        QTimer::singleShot(550, &e, [&] {
            auto snapshotImage = e.grab();
            // Widget redirection during QWidget::grab can omit the native QPainter pass.
            QPainter overlay(&snapshotImage);
            overlay.translate(e.v->mapTo(&e, QPoint(0, 0)));
            e.v->paintOverlay(overlay);
            overlay.end();
            snapshotImage.save("build/preview.png");
            writeFile(e.w, "build/mill.strata", e.w.bounds());
            auto image = e.v->renderImage();
            writeFile(e.w, "build/mill.bp", e.w.bounds(), image);
            writeFile(e.w, "build/mill.litematic", e.w.bounds(), image);
            auto index = indexLayers(e.w, e.w.bounds());
            auto layer = readLayer(e.w, e.w.bounds(), 6, index);
            if (!layerImage(layer, index, e.w.title).save("build/mill-layer.png")) {
                app.exit(1);
                return;
            }
            app.exit(args.contains("--check-ui") ? guiChecks(e) : 0);
        });
    return app.exec();
}
