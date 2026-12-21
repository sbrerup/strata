#include "assistpanel.h"
#include "editor.h"

namespace {
void expect(bool pass, const QString &what) {
    if (!pass)
        fail("Codex integration: " + what);
}

// Intercept the simulated sign-in URL without starting a browser or loading a page.
struct LoginCapture : QTextBrowser {
    QUrl received;
    void doSetSource(const QUrl &url, QTextDocument::ResourceType) override { received = url; }
};

// Windows cannot run a script directly. npm installs codex as a command file too.
QFileInfo server(const QString &fixture, [[maybe_unused]] const QString &node,
                 [[maybe_unused]] const QTemporaryDir &home) {
#ifdef Q_OS_WIN
    QFile wrapper(home.filePath("codex.cmd"));
    expect(QFileInfo(node).isExecutable() && wrapper.open(QIODevice::WriteOnly), "command wrapper");
    wrapper.write(QString("@\"%1\" \"%2\" %*\r\n")
                      .arg(QDir::toNativeSeparators(node), QDir::toNativeSeparators(fixture))
                      .toUtf8());
    return QFileInfo(wrapper.fileName());
#else
    return QFileInfo(fixture);
#endif
}
} // namespace

int codexChecks(const QString &fixture, const QString &node) {
    try {
        QTemporaryDir home;
        expect(home.isValid() && QFileInfo(fixture).fileName() == "codexfixture.js", "missing test server");
        const auto program = server(fixture, node, home);
        expect(program.isExecutable(), "missing test server");
        const auto log = home.filePath("calls");
        qputenv("HOME", home.path().toUtf8());
        qputenv("CODEX_HOME", home.path().toUtf8());
        qputenv("STRATA_CODEX_BIN", program.absoluteFilePath().toUtf8());
        qputenv("STRATA_TEST_LOG", log.toUtf8());
        for (auto k : {"STRATA_AI_KEY", "CODEX_API_KEY", "OPENAI_API_KEY"})
            qputenv(k, "fake-key");
        auto calls = [&] {
            QFile f(log);
            return f.open(QIODevice::ReadOnly) ? f.readAll() : QByteArray();
        };
        auto scenario = [&](const char *name) {
            qputenv("STRATA_TEST_SCENARIO", name);
            QFile f(log);
            expect(f.open(QIODevice::WriteOnly), "fixture log");
        };
        LoginCapture browser;
        QDesktopServices::setUrlHandler("https", &browser, "setSource");
        auto reset = qScopeGuard([] { QDesktopServices::unsetUrlHandler("https"); });
        Editor e(true);
        e.load(loadFile(":/examples/Gabled Cottage.strata"));
        e.setSelection(e.w.parts.first().source);
        e.assistTab->click();
        auto panel = e.assistPanel;
        auto run = panel->findChild<QPushButton *>("assistRun");
        auto disconnect = panel->findChild<QPushButton *>("assistDisconnect");
        auto connected = panel->findChild<QLabel *>("assistConnected");
        auto status = panel->findChild<QLabel *>("assistStatus");
        auto prompt = panel->findChild<QPlainTextEdit *>("assistPrompt");
        auto linked = [&] {
            return run->text() == "Preview proposal" && !disconnect->isHidden() &&
                   connected->text() == "ChatGPT Plus";
        };
        expect(run->text() == "Connect Codex" && calls().isEmpty(), "default is idle until Connect");
        scenario("read-only");
        run->click();
        expect(!linked() && status->text().contains("writable") && !status->text().contains("/private"),
               "explain profile startup failure without exposing server logs");
        for (auto test : {"api", "signed-out", "custom"}) {
            scenario(test);
            run->click();
            expect(!linked() && !calls().contains("thread/start") && browser.received.isEmpty(),
                   QString("cannot send via ") + test);
        }
        scenario("browser");
        run->click();
        expect(linked() && browser.received.host() == "auth.openai.com" &&
                   calls().contains("account/login/start") && calls().count("account/read") == 2 &&
                   !calls().contains("thread/start"),
               "browser handshake");
        disconnect->click();
        expect(!linked() && !calls().contains("account/logout"), "disconnect leaves Codex signed in");
        auto connectExisting = [&](const char *name = "normal") {
            scenario(name);
            run->click();
            expect(linked() && calls().count("account/read") == 1 &&
                       !calls().contains("account/login/start") && !calls().contains("thread/start"),
                   "existing account without sending");
        };
        connectExisting();
        e.load(loadFile(":/examples/Gabled Cottage.strata"));
        e.setSelection(e.w.parts.first().source);
        e.assistTab->click();
        expect(linked(), "keep connection on project change");
        prompt->setPlainText("Warm up the cottage roof and carry it through the other sections.");
        // Drive nested dialogs in one event loop, including a visual follow-up.
        auto review = [&](QString test, int expectedPreviews = 0) {
            scenario(test.toUtf8().constData());
            int shares = 0, previews = 0;
            bool identity = true, untouched = true, valid = true, cancelled = false;
            QObject scope;
            QElapsedTimer clock;
            clock.start();
            QTimer watchdog;
            watchdog.setSingleShot(true);
            QObject::connect(&watchdog, &QTimer::timeout, &scope, [&] {
                valid = false;
                if (auto active = qobject_cast<QDialog *>(QApplication::activeModalWidget())) {
                    qWarning() << "Timed out in" << active->objectName() << calls();
                    active->reject();
                }
            });
            watchdog.start(6000);
            std::function<void()> tick = [&] {
                auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
                if (!d) {
                    QTimer::singleShot(5, &scope, tick);
                    return;
                }
                untouched &= !e.w.revision;
                if (clock.elapsed() > 3500) {
                    valid = false;
                    d->reject();
                    return;
                }
                if (d->objectName() == "assistShare" && ++shares <= 2) {
                    auto grant = d->findChild<QCheckBox *>("assistToolConsent");
                    identity &= grant && !grant->isChecked();
                    if (grant && test.startsWith("tools-"))
                        grant->click();
                    auto who = d->findChild<QLabel *>("assistIdentity");
                    auto text = d->findChild<QPlainTextEdit *>("assistPayload");
                    identity &= text->isReadOnly() && text->toPlainText().contains("Selected part");
                    d->findChild<QCheckBox *>("assistFullRequest")->click();
                    auto payload = text->toPlainText();
                    identity &= QJsonDocument::fromJson(payload.toUtf8()).object().contains("context");
                    const auto display = test == "no-email" ? "Lab" : "builder@example.invalid";
                    identity &= who && who->text().contains(display) && payload.contains("Roof profile") &&
                                !payload.contains("fake-key");
                    if (test == "decline")
                        return d->reject();
                    QTimer::singleShot(1, &scope, tick);
                    d->findChild<QPushButton *>("export")->click();
                } else if (d->objectName() == "assistPending") {
                    if (test == "hang" && calls().contains("turn/start")) {
                        cancelled = true;
                        d->findChild<QPushButton *>("assistCancel")->click();
                    } else
                        QTimer::singleShot(5, &scope, tick);
                } else if (d->objectName() == "assistReview" && ++previews <= 2) {
                    auto apply = d->findChild<QPushButton *>("assistApply");
                    if (test == "bad-plan") {
                        valid &= !apply->isEnabled();
                        return d->reject();
                    }
                    valid &= apply->isEnabled() && apply->text().contains("54");
                    if (!valid || test != "normal")
                        return d->reject();
                    if (previews == 1) {
                        d->findChild<QCheckBox *>("assistAngles")->setChecked(true);
                        d->findChild<QLineEdit *>("assistFollowup")->setText("Try birch instead");
                        QTimer::singleShot(1, &scope, tick);
                        d->findChild<QPushButton *>("assistRefine")->click();
                    } else
                        apply->click();
                } else {
                    valid = false;
                    d->reject();
                }
            };
            QTimer::singleShot(0, &scope, tick);
            run->click();
            expect(identity && untouched && valid && shares == (test == "normal" ? 2 : 1),
                   test + " consent and review");
            expect(previews == expectedPreviews, test + " previews");
            if (test == "decline")
                expect(calls().isEmpty(), "no process on declined request");
            if (test.startsWith("switched") || test == "no-isolation")
                expect(!calls().contains("turn/start"), test + " prevented transmission");
            if (test == "hang")
                expect(cancelled, "cancel pending request");
            if (test != "normal")
                expect(!e.w.revision, test + " kept original");
        };
        review("decline");
        for (auto account : {"personal", "no-email"}) {
            disconnect->click();
            connectExisting(account);
            review(account, 1);
            expect(linked() && calls().count("turn/start") == 1,
                   "displaying an account with missing fields preserves the connection");
        }
        disconnect->click();
        connectExisting();
        review("delayed-workspace", 1);
        expect(calls().count("account/read") == 2 && calls().count("turn/start") == 1,
               "wait for workspace discovery before sending");
        for (auto changed : {"switched", "switched-workspace", "switched-late"}) {
            review(changed);
            expect(!linked(), "must reconnect after account or workspace change");
            connectExisting();
        }
        review("no-isolation");
        review("hang");
        review("model-error");
        expect(linked() && status->text().contains("model") && !status->text().contains("private"),
               "distinguish unavailable model from connection failures");
        review("unauthorized");
        expect(!linked() && status->text().contains("Connect again"), "HTTP 401 requires reconnection");
        connectExisting();
        review("partial-only");
        expect(status->text().contains("no final proposal"), "never use a partial answer");
        review("oversized");
        expect(status->text().contains("256 KiB"), "bound answers embedded in the completed turn");
        review("turn-items", 1);
        review("already-complete", 1);
        review("bad-plan", 1);
        review("tools-repair", 1);
        expect(calls().contains("repair-verified"), "repair and reference checked draft");
        for (auto test :
             {"unrequested", "tools-mismatch", "tools-write", "tools-namespace", "tools-duplicate"}) {
            review(test);
            expect(status->text().contains("unsupported action"), "reject tool calls without authorization");
        }
        review("tools-budget");
        expect(status->text().contains("budget"), "enforce per-turn call limit");
        review("tools-fake");
        expect(status->text().contains("unknown draft"), "reject untested IDs");
        review("normal", 2);
        expect(e.w.history.size() == 1 && base(nameOf(e.w.get({0, 5, 0}))) == "minecraft:birch_stairs",
               "apply only refined proposal");
        e.w.undo();
        expect(!e.w.revision, "single undo");
        qInfo("Codex sign-in, session checks, consent, refinement, validation and undo passed");
        return 0;
    } catch (const std::exception &error) {
        qCritical("%s", error.what());
        return 1;
    }
}
