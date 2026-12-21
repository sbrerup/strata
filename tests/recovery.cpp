#include "editor.h"
#include "metadata.h"
#include <QTest>
#include <iostream>

namespace {
void check(bool ok, const QString &why) {
    if (!ok)
        fail("Recovery check failed: " + why);
}
void settle(Editor &e) {
    check(QTest::qWaitFor([&] { return !e.recovery->busy(); }, 10000), "background writer");
}
QStringList files(const QDir &folder) {
    return folder.entryList(QDir::Files, QDir::Name);
}
} // namespace

// Leave unsaved work behind in a program that never gets to close.
int recoveryFixture(const QString &folder) {
    Editor e(true);
    e.recovery = std::make_unique<Recovery>(e, folder);
    e.load(World{}, QDir(folder).filePath("saved/Lighthouse.strata"));
    e.w.title = "Lighthouse";
    e.apply("Unsaved work", [&] { e.w.put({1, 2, 3}, block("gold_block")); });
    e.recovery->update();
    settle(e);
    std::cout << "ready" << std::endl;
    QThread::sleep(60);
    return 1;
}

void recoveryChecks(Editor &e) {
    QTemporaryDir tmp;
    check(tmp.isValid() && QDir(tmp.path()).mkpath("saved"), "temporary folder");
    const QDir folder(tmp.path());
    auto reset = qScopeGuard([&] { e.recovery.reset(); });
    e.recovery = std::make_unique<Recovery>(e, tmp.path());
    // Press one button if the dialog appears.
    auto offer = [&](const QString &text) {
        bool pressed = false;
        QTimer timer;
        timer.setSingleShot(true);
        QObject::connect(&timer, &QTimer::timeout, &e, [&] {
            auto box = qobject_cast<QMessageBox *>(QApplication::activeModalWidget());
            check(box && box->objectName() == "recovery", "recovery dialog");
            for (auto b : box->buttons())
                if (b->text() == text) {
                    pressed = true;
                    b->click();
                    return;
                }
            box->reject();
        });
        timer.start(0);
        e.recovery->offer();
        return pressed;
    };
    auto copy = [&] {
        const auto found = folder.entryList({"*.strata"}, QDir::Files);
        check(found.size() == 1, "one copy");
        QFile file(folder.filePath(found.first()));
        check(file.open(QIODevice::ReadOnly), "readable copy");
        return loadProjectBytes(file.readAll());
    };

    const auto path = folder.filePath("saved/house.strata");
    e.load(World{}, path);
    e.recovery->update();
    check(!e.recovery->busy() && files(folder).isEmpty(), "nothing to keep without changes");
    e.apply("One", [&] { e.w.put({}, block("stone")); });
    e.recovery->update();
    settle(e);
    check(files(folder).size() == 2 && copy().get({}) == block("stone") && !QFile::exists(path),
          "keep unsaved work apart from the project");
    check(!offer("Recover"), "never offer a copy that another window is using");
    e.w.title = "Renamed";
    e.recovery->update();
    settle(e);
    check(copy().title == "Renamed", "keep details that are not blocks");
    e.w.title = "Untitled";
    e.undo();
    e.recovery->update();
    check(files(folder).isEmpty(), "undoing every change leaves nothing to recover");

    // A project keeps changing, and gains block states, while a copy is written.
    e.load(sample());
    for (int i = 0; i < 12; ++i) {
        e.apply("Edit", [&] { e.w.put({i, 90, 0}, block(QString("strata_check:before_%1").arg(i))); });
        auto expected = metadata::snapshot(e.w);
        e.recovery->update();
        for (int j = 0; j < 40; ++j)
            e.apply("Edit", [&] {
                e.w.put({j, 91, i}, block(QString("strata_check:during_%1_%2").arg(i).arg(j)));
            });
        settle(e);
        const auto written = copy();
        bool same = written.count == expected.count && written.parts == expected.parts;
        expected.visit(expected.bounds(),
                       [&](Pos p, Id) { same = same && metadata::sameCell(written, expected, p); });
        check(same, "a copy holds one moment of the project");
    }
    e.recovery->update();
    e.recovery->clear();
    settle(e);
    check(files(folder).isEmpty(), "discard a copy that is still being written");
    e.apply("Edit", [&] { e.w.put({0, 95, 0}, block("stone")); });
    e.projectPath = path;
    e.recovery->update();
    settle(e);
    check(files(folder).size() == 2 && e.save() && files(folder).isEmpty(), "saving removes the copy");

    // End a second program while it holds unsaved work.
    QProcess other;
    other.start(QCoreApplication::applicationFilePath(),
                {"-platform", "offscreen", "--test-recovery", tmp.path()});
    check(other.waitForStarted(5000) && QTest::qWaitFor([&] { return other.canReadLine(); }, 20000) &&
              other.readLine().trimmed() == "ready",
          "second program");
    check(!offer("Recover"), "leave a running program's copy alone");
    other.kill();
    check(other.waitForFinished(5000) && files(folder).size() == 2, "copy outlives its program");
    e.load(World{});
    check(offer("Not now") && !e.w.count && folder.entryList({"*.strata"}, QDir::Files).size() == 1,
          "keep the copy for later");
    check(offer("Recover") && e.w.get({1, 2, 3}) == block("gold_block") && e.w.count == 1 &&
              e.w.title == "Lighthouse" && e.modified() && !e.w.extensions.contains("Recovery") &&
              e.projectPath == folder.filePath("saved/Lighthouse.strata") && !QFile::exists(e.projectPath),
          "recover the design, its name and where it was saved");
    e.recovery->update();
    check(!e.recovery->busy() && files(folder).size() == 2, "recovered work stays protected until it is saved");
    check(e.save() && files(folder).isEmpty() && loadFile(e.projectPath).count == 1, "save recovered work");

    // Two leftovers. One cannot be read.
    auto leave = [&](const QString &name, const QByteArray &bytes) {
        QFile file(folder.filePath(name));
        check(file.open(QIODevice::WriteOnly) && file.write(bytes) == bytes.size(), "leftover copy");
    };
    e.load(World{});
    leave("a.strata", "not a project");
    leave("b.strata", projectBytes(e.w));
    check(offer("Delete copy") && files(folder) == QStringList{"a.unreadable"} && !e.modified(),
          "delete a copy and set an unreadable one aside");
    check(!offer("Recover"), "nothing left to offer");
}
