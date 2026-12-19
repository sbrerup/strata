#include "assistagent.h"
#include "world.h"
#include <QtEndian>

void formatGuardChecks() {
    auto check = [](bool ok, const char *why) {
        if (!ok)
            fail(QString("Format safety check failed: ") + why);
    };
    auto rejects = [](auto fn) {
        try {
            fn();
        } catch (const std::runtime_error &) {
            return true;
        }
        return false;
    };
    QTemporaryDir tmp;
    check(tmp.isValid(), "temporary folder");
    World dig;
    const Box trench({-2, 0, 0}, {2, 0, 0});
    dig.intent.mark(trench, true, "Excavation");
    auto excavation = tmp.filePath("trench.strata");
    writeFile(dig, excavation, trench);
    for (auto format : {QString("bp"), QString("litematic")}) {
        auto source = excavation;
        auto run = [&](QStringList args) {
            QProcess client;
            client.start(QCoreApplication::applicationFilePath(),
                         QStringList{"--agent", source, "export", format} + args);
            check(client.waitForFinished(10000) && client.exitCode() == 0, "export with file agent");
            return QJsonDocument::fromJson(client.readAllStandardOutput()).object();
        };
        auto review = run({});
        auto report = review["export"].toObject();
        check(report["roundtrip_verified"].toBool() && !report["thumbnail"].toBool() &&
                  report["clear_cells"].toInt() == 5 &&
                  report["warnings"].toArray().first().toString().contains("remove existing blocks"),
              "warn about every clear cell");
        auto copy = tmp.filePath("trench." + format);
        auto approval = run({"--approve", review["review_token"].toString(), "--output", copy});
        check(approval["saved"].toBool() && clearCount(loadFile(copy), trench) == 5,
              "approved export retains clear cells");

        source = ":/examples/Four Lanterns Court.strata";
        const auto png = tmp.filePath(format + ".png");
        auto pictured = run({"--png", png});
        check(pictured["export"].toObject()["thumbnail"].toBool(), "visible design thumbnail");
        QFile deliver(tmp.filePath("court." + format));
        auto approved =
            run({"--approve", pictured["review_token"].toString(), "--output", deliver.fileName()});
        check(approved["saved"].toBool() && deliver.open(QIODevice::ReadOnly), "read approved export");
        const auto bytes = deliver.readAll();
        const int size = format == "bp" ? 96 : 140;
        auto expected = QImage(png)
                            .convertToFormat(QImage::Format_RGB32)
                            .scaled(size, size, Qt::IgnoreAspectRatio, Qt::SmoothTransformation)
                            .convertToFormat(QImage::Format_ARGB32);
        check(!expected.isNull() && expected.pixel(0, 0) != expected.pixel(size / 2, size / 2),
              "thumbnail contains the design");
        if (format == "bp") {
            QDataStream stream(bytes);
            quint32 magic;
            QByteArray header, thumbnail;
            stream >> magic >> header >> thumbnail;
            check(QImage::fromData(thumbnail).convertToFormat(QImage::Format_ARGB32) == expected,
                  "Axiom thumbnail matches reviewed pixels");
        } else {
            auto image = decode(gzipData(bytes, false)).at("Metadata").at("PreviewImageData").bytes;
            QByteArray payload(size * size * 4, Qt::Uninitialized);
            qToBigEndian<quint32>(expected.constBits(), size * size, payload.data());
            check(image == payload, "Litematica preview matches reviewed pixels");
        }
    }
    auto path = tmp.filePath("project.strata");
    auto bytes = [&] {
        QFile f(path);
        check(f.open(QIODevice::ReadOnly), "read project");
        return f.readAll();
    };
    auto root = [&] { return decode(gzipData(bytes(), false)); };
    auto fixture = [&](const Tag &tag) {
        QFile f(path);
        auto data = gzipData(encode(tag), true);
        check(f.open(QIODevice::WriteOnly) && f.write(data) == data.size(), "write fixture");
    };

    World w;
    w.put({-2, 0, 0}, block("stone"));
    w.put({1, 0, 0}, block("stone"));
    writeFile(w, path, w.bounds());
    auto legacy = root();
    check(legacy.value("StrataVersion") == 1, "simple projects remain readable by 1.0");
    legacy["Project"].fields.erase("Parts");
    fixture(legacy);
    auto old = loadFile(path);
    check(old.count == 2 && old.parts.empty(), "1.0 project without Parts");
    w.parts.append({"Bay", {{-2, 0, 0}, {-1, 1, 1}}, {{1, 0, 0}}});
    writeFile(w, path, w.bounds());
    auto linked = root();
    check(linked.value("StrataVersion") == 3 && loadFile(path).parts == w.parts, "protect links from 1.0");
    linked["StrataVersion"] = 1;
    fixture(linked);
    check(loadFile(path).parts == w.parts, "recover version 1 with part metadata");
    linked["StrataVersion"] = 4;
    fixture(linked);
    check(rejects([&] { loadFile(path); }), "reject unknown project version");

    World special;
    special.put({1, 0, 0}, block("void_air"));
    special.put({2, 0, 0}, block("cave_air"));
    writeFile(special, path, special.bounds());
    auto reopened = loadFile(path);
    check(root().value("StrataVersion") == 2 && reopened.get({1, 0, 0}) == block("void_air") &&
              reopened.get({2, 0, 0}) == block("cave_air"),
          "native technical states");

    // The regular editor asks the builder to acknowledge the static copy.
    // A headless agent must not bypass that prompt, even on a renamed file.
    path = tmp.filePath("scheduled.litematic");
    writeFile(w, path, w.bounds());
    QByteArray digest;
    check(assist::agentInput(path, &digest).count == 2 &&
              digest == QCryptographicHash::hash(bytes(), QCryptographicHash::Sha256),
          "hash and load a static import");
    for (auto key : {"PendingBlockTicks", "PendingFluidTicks"}) {
        auto data = root();
        auto &ticks = data["Regions"].fields.begin()->second[key] = Tag::array();
        ticks.list.push_back(Tag{});
        fixture(data);
        check(loadFile(path).extensions.value("ImportWarnings").value("ScheduledUpdates") &&
                  rejects([&] { assist::agentInput(path); }),
              "warn before editing a scheduled import");
        writeFile(w, path, w.bounds());
    }

    path = tmp.filePath("project.strata");
    Tag nested;
    auto leaf = &nested;
    for (int i = 0; i < 100; ++i)
        leaf = &(*leaf)["child"];
    check(decode(encode(nested)).type == 10, "depth boundary");
    const auto saved = bytes();
    // In a project the entity sits under the root and a list, exceeding the same depth limit.
    w.entities.list.push_back(nested);
    check(rejects([&] { writeFile(w, path, w.bounds()); }) && bytes() == saved,
          "old save survives failed write");
    Tag malformed;
    malformed["bad"] = Tag::scalar(11);
    malformed["bad"].bytes = "x";
    check(rejects([&] { encode(malformed); }), "partial integer array");
}
