#include "assistplanner.h"
#include "assist.h"
#include "assistpanel.h"
#include "editor.h"
#include <QApplication>
#include <QCheckBox>
#include <QDialog>
#include <QDialogButtonBox>
#include <QLineEdit>
#include <QNetworkAccessManager>
#include <QPushButton>

namespace {
using Object = QJsonObject;
using Array = QJsonArray;

void expect(bool pass, QString name) {
    if (!pass)
        fail("Assist planner test failed: " + name);
}

Object firstStep(const Array &plans, int index = 0) {
    return plans.at(index).toObject().value("steps").toArray().at(0).toObject();
}

struct TemporaryVariable {
    const char *name;
    QByteArray old;
    TemporaryVariable(const char *key, QByteArray value) : name(key), old(qgetenv(key)) {
        qputenv(name, value);
    }
    ~TemporaryVariable() {
        if (old.isNull())
            qunsetenv(name);
        else
            qputenv(name, old);
    }
};

// Exercise the real asynchronous response path without a socket, API key or
// network service. The test controls when the reply completes.
struct FakeReply final : QNetworkReply {
    QByteArray data;
    explicit FakeReply(QObject *owner) : QNetworkReply(owner) { open(QIODevice::ReadOnly); }
    qint64 bytesAvailable() const override { return data.size() + QNetworkReply::bytesAvailable(); }
    qint64 readData(char *buffer, qint64 max) override {
        if (data.isEmpty())
            return -1;
        auto n = std::min<qint64>(max, data.size());
        memcpy(buffer, data.constData(), n);
        data.remove(0, n);
        return n;
    }
    void complete(QByteArray body, int status = 200) {
        data = std::move(body);
        setAttribute(QNetworkRequest::HttpStatusCodeAttribute, status);
        emit readyRead();
        if (!isFinished()) {
            setFinished(true);
            emit finished();
        }
    }
    void abort() override {
        if (isFinished())
            return;
        setError(OperationCanceledError, "cancelled");
        setFinished(true);
        emit finished();
    }
};
struct FakeModel final : QNetworkAccessManager {
    QNetworkRequest request;
    QByteArray body;
    QPointer<FakeReply> pending;
    QNetworkReply *createRequest(Operation op, const QNetworkRequest &req, QIODevice *input) override {
        expect(op == PostOperation && input, "model POST");
        request = req;
        body = input->readAll();
        return pending = new FakeReply(this);
    }
};

// Exercise the complete two-request UI flow without sending any project data.
void modelReview(Editor &e) {
    TemporaryVariable endpoint("STRATA_AI_URL", "https://fixture.invalid/v1/chat/completions");
    TemporaryVariable model("STRATA_AI_MODEL", "fixture");
    TemporaryVariable key("STRATA_AI_KEY", "never-show-the-key");
    e.load(loadFile(":/examples/Gabled Cottage.strata"));
    e.setSelection(e.w.parts.first().source);
    FakeModel api;
    AssistPanel panel(e, &api);
    auto provider = panel.findChild<QComboBox *>("assistProvider");
    provider->setCurrentIndex(provider->findData("endpoint"));
    expect(provider->currentData() == "endpoint", "explicit endpoint test mode");
    panel.findChild<QPlainTextEdit *>("assistPrompt")->setPlainText("Show a lighter roof");
    auto run = panel.findChild<QPushButton *>("assistRun");
    bool consent = false;
    QTimer::singleShot(0, &panel, [&] {
        if (auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget())) {
            auto payload = d->findChild<QPlainTextEdit *>("assistPayload");
            consent = payload && payload->isReadOnly() && payload->toPlainText().contains("Roof profile") &&
                      !payload->toPlainText().contains("never-show-the-key");
            d->reject();
        }
    });
    run->click();
    expect(consent && api.body.isEmpty() && !e.w.revision, "cancel before transmission");
    int shares = 0, responses = 0, previews = 0;
    bool firstOriginal = true, seenPair = false, refined = false;
    std::function<void()> advance = [&] {
        auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
        if (!d)
            return;
        if (d->objectName() == "assistShare" && shares < 2) {
            ++shares;
            QTimer::singleShot(0, &panel, advance);
            d->findChild<QPushButton *>("export")->click();
        } else if (d->objectName() == "assistPending" && responses < 2) {
            QTimer::singleShot(1, &panel, advance);
            if (!api.pending || api.pending->isFinished())
                return;
            bool followup = ++responses == 2;
            if (followup)
                seenPair = api.body.contains("image_url") && api.body.contains("previousReport") &&
                           api.body.contains("oak_stairs") && api.body.contains("Try birch");
            else
                firstOriginal = api.body.contains("Show a lighter roof") && !api.body.contains("image_url");
            Object step{{"op", "replace"},
                        {"from", "spruce_stairs"},
                        {"to", followup ? "birch_stairs" : "oak_stairs"},
                        {"linked", true}};
            Object plan{{"title", "Pale roof"}, {"steps", Array{step}}};
            auto content = QString::fromUtf8(QJsonDocument(Object{{"plans", Array{plan}}}).toJson());
            Object message{{"message", Object{{"content", content}}}};
            api.pending->complete(QJsonDocument(Object{{"choices", Array{message}}}).toJson());
        } else if (d->objectName() == "assistReview" && previews < 2) {
            auto apply = d->findChild<QPushButton *>("assistApply");
            if (!apply->isEnabled() || !apply->text().contains("54") || e.w.revision) {
                d->reject();
                return;
            }
            if (++previews == 1) {
                d->findChild<QCheckBox *>("assistAngles")->setChecked(true);
                d->findChild<QLineEdit *>("assistFollowup")->setText("Try birch");
                QTimer::singleShot(0, &panel, advance);
                d->findChild<QPushButton *>("assistRefine")->click();
            } else {
                refined =
                    d->findChild<QPlainTextEdit *>("assistFindings")->toPlainText().contains("Birch stairs");
                apply->click();
            }
        } else
            d->reject();
    };
    QTimer::singleShot(0, &panel, advance);
    run->click();
    expect(shares == 2 && responses == 2 && previews == 2 && firstOriginal && seenPair && refined &&
               e.w.history.size() == 1 && base(nameOf(e.w.get({0, 5, 0}))) == "minecraft:birch_stairs",
           "two consents, two views, one approved edit");
    e.load(World{});
}

void modelTests() {
    TemporaryVariable endpoint("STRATA_AI_URL", "http://example.invalid/chat");
    TemporaryVariable model("STRATA_AI_MODEL", "fixture");
    TemporaryVariable key("STRATA_AI_KEY", "mock-key");
    Array plans;
    QString error;
    int calls = 0;
    FakeModel api;
    QImage ref(1280, 640, QImage::Format_RGB32);
    ref.fill(Qt::green);
    ref.setText("Comment", "private metadata");
    const auto request = [&](QImage reference = QImage{}) {
        return assist::requestPlans(
            &api, "switch material", {{"blocks", 54}}, {{"title", "roof"}}, reference,
            [&](Array values, QString reason) {
                calls++;
                plans = values;
                error = reason;
            },
            &api);
    };
    expect(!request() && calls == 1 && !error.isEmpty() && !api.pending, "never HTTP to a remote host");
    qputenv("STRATA_AI_URL", "http://127.0.0.1:8080/v1/chat/completions");
    auto received = request(ref);
    expect(received == api.pending && api.pending && calls == 1, "deferred callback");
    expect(api.request.rawHeader("Authorization") == "Bearer mock-key" &&
               api.request.attribute(QNetworkRequest::RedirectPolicyAttribute).toInt() ==
                   QNetworkRequest::ManualRedirectPolicy &&
               !api.body.contains("mock-key"),
           "credentials and redirects");
    auto body = QJsonDocument::fromJson(api.body).object();
    auto parts = body["messages"].toArray().at(1).toObject()["content"].toArray();
    auto embedded = parts.at(1).toObject()["image_url"].toObject()["url"].toString();
    auto png = QImage::fromData(QByteArray::fromBase64(embedded.section(',', 1).toLatin1()));
    expect(body["model"] == "fixture" &&
               parts.at(0).toObject()["text"].toString().contains("switch material") &&
               png.size() == QSize(1024, 512) && png.text("Comment").isEmpty(),
           "reference scaled, no metadata");
    const Object answer{{"title", "Inspect"}, {"steps", Array{Object{{"op", "check"}}}}};
    auto content = QString::fromUtf8(QJsonDocument(Object{{"plans", Array{answer}}}).toJson());
    const Object choice{{"message", Object{{"content", content}}}};
    api.pending->complete(QJsonDocument(Object{{"choices", Array{choice}}}).toJson());
    expect(calls == 2 && error.isEmpty() && plans == Array{answer}, "chat completion parsed");
    request();
    expect(!api.body.contains("image_url"), "reference omitted");
    api.pending->complete("not JSON");
    expect(calls == 3 && !error.isEmpty() && plans.isEmpty(), "malformed response");
    request()->abort();
    expect(calls == 4 && error.contains("cancelled"), "cancel");
    request();
    api.pending->complete(QByteArray(256 * 1024 + 1, 'a'));
    expect(calls == 5 && error.contains("256"), "bounded response");
    request();
    api.pending->complete("mock-key", 302);
    expect(calls == 6 && error.contains("302") && !error.contains("mock-key"),
           "redirect rejected without echo");

    // Drive the real modal form. Only the fake transport inspects accepted
    // settings, and Cancel or failed validation must preserve the current state.
    const auto original = assist::modelUrl();
    const QString other = "https://models.invalid/chat/completions";
    auto configure = [&](auto action) {
        bool seen = false;
        QTimer timer;
        timer.setSingleShot(true);
        QObject::connect(&timer, &QTimer::timeout, [&] {
            auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
            if (!d)
                return;
            auto address = d->findChild<QLineEdit *>("assistModelUrl");
            auto modelField = d->findChild<QLineEdit *>("assistModelName");
            auto password = d->findChild<QLineEdit *>("assistModelKey");
            auto actions = d->findChild<QDialogButtonBox *>();
            if (address && modelField && password && actions && password->text().isEmpty() &&
                password->echoMode() == QLineEdit::Password) {
                seen = true;
                action(d, address, modelField, password, actions->button(QDialogButtonBox::Save));
            }
            if (d->isVisible())
                d->reject();
        });
        timer.start(0);
        bool accepted = assist::configureModel(nullptr);
        expect(seen, "settings form keeps stored secrets out of the password field");
        return accepted;
    };
    bool cancelled = configure([&](QDialog *d, auto url, auto name, auto secret, auto) {
        url->setText(other);
        name->setText("cancelled");
        secret->setText("unused");
        d->reject();
    });
    expect(!cancelled && assist::modelUrl() == original && assist::modelName() == "fixture",
           "cancel settings");
    for (const auto invalidUrl :
         {"http://models.invalid/chat", "https://models.invalid", "https://models.invalid/chat#incomplete",
          "https://user@models.invalid/chat"}) {
        bool invalid = configure([&](auto, auto url, auto, auto, auto save) {
            url->setText(invalidUrl);
            save->click();
        });
        expect(!invalid && assist::modelUrl() == original, "settings reject invalid endpoints");
    }
    bool cleared = false;
    bool saved = configure([&](auto, auto url, auto name, auto secret, auto save) {
        secret->setText("old-server-key");
        url->setText(other);
        cleared = secret->text().isEmpty();
        name->setText("override");
        save->click();
    });
    expect(saved && cleared && assist::modelUrl() == QUrl(other) && assist::modelName() == "override" &&
               qgetenv("STRATA_AI_MODEL") == "fixture" && qgetenv("STRATA_AI_KEY") == "mock-key",
           "session override");
    auto auth = [&] {
        auto reply = request();
        expect(reply != nullptr, "configured fake request");
        auto header = api.request.rawHeader("Authorization");
        reply->abort();
        return header;
    };
    expect(auth().isEmpty(), "never forward environment credentials to a new endpoint");
    saved = configure([&](auto, auto, auto, auto password, auto save) {
        password->setText("session-key");
        save->click();
    });
    expect(saved && auth() == "Bearer session-key", "use session credentials");
    saved = configure([&](QDialog *d, auto, auto name, auto, auto save) {
        if (!d->findChild<QCheckBox *>("assistKeepKey")->isChecked())
            return;
        name->setText("another-model");
        save->click();
    });
    expect(saved && auth() == "Bearer session-key" && assist::modelName() == "another-model",
           "explicitly retain a key for the same endpoint");
    saved = configure([&](auto, auto url, auto, auto, auto save) {
        url->setText("https://models.invalid/other-endpoint");
        save->click();
    });
    expect(saved && auth().isEmpty(), "do not reuse a session key after changing the path");
    saved = configure([&](QDialog *d, auto, auto, auto, auto) {
        d->findChild<QPushButton *>("assistModelDefaults")->click();
    });
    expect(saved && assist::modelUrl() == original && assist::modelName() == "fixture" &&
               auth() == "Bearer mock-key",
           "restore environment defaults");
}
} // namespace

void assistPlannerChecks(Editor &e) {
    auto options = [](QString prompt, Object context = {}, Object previous = {}) {
        return assist::localPlans(prompt, context, previous);
    };
    Object ctx{{"dimensions", Array{7, 10, 1}},
               {"selection", Array{Array{0, 5, 0}, Array{6, 8, 0}}},
               {"materials", Object{{"minecraft:spruce_stairs", 6}, {"minecraft:oak_slab", 1}}}};
    ctx["parts"] = Array{Object{{"name", "Roof profile"}, {"area", ctx.value("selection")}, {"copies", 8}}};
    auto lighter = options("Make the whole roof lighter. Keep the ridge and pitch.", ctx);
    auto oak = firstStep(lighter);
    expect(lighter.size() == 2 && oak["from"] == "spruce_stairs" && oak["to"] == "oak_stairs" &&
               oak["linked"].toBool() && firstStep(lighter, 1)["to"] == "birch_stairs",
           "linked lighter roof");
    auto explicitEdit =
        firstStep(options("Replace spruce stairs with dark oak stairs across all copies", ctx));
    expect(explicitEdit["from"] == "spruce_stairs" && explicitEdit["to"] == "dark_oak_stairs" &&
               explicitEdit["linked"].toBool(),
           "explicit multi-word materials");
    auto inferred = firstStep(options("Switch these to oak across all linked copies", ctx));
    expect(inferred["from"] == "spruce_stairs" && inferred["to"] == "oak_stairs", "infer selected stairs");
    expect(firstStep(options("Inspect the roof profile", ctx))["part"] == "Roof profile", "named part");
    auto revised = firstStep(options("Use birch instead, source only", ctx, lighter.at(0).toObject()));
    expect(revised["to"] == "birch_stairs" && !revised["linked"].toBool(), "refine");
    auto alt = firstStep(options("Try another variation", ctx, lighter.at(0).toObject()));
    expect(alt["to"] == "birch_stairs" && alt["linked"].toBool(), "variant refinement");
    auto scale = firstStep(options("Make this tower 30% taller", ctx));
    expect(scale["axis"] == "y" && scale["length"].toInt() == 13, "proportional resize");
    expect(firstStep(options("Widen by two along X", ctx))["length"].toInt() == 9, "relative resize");
    Object road{{"name", "Road and parapets"}, {"area", Array{Array{0, 16, -5}, Array{155, 20, 5}}}};
    for (QString prompt : {"Widen Road and parapets by 2 along Z, repeat center",
                           "Widen Road and parapets by two along Z, repeat the centre"}) {
        auto widened = firstStep(options(prompt, {{"parts", Array{road}}}));
        expect(widened["part"] == "Road and parapets" && widened["axis"] == "z" &&
                   widened["length"].toInt() == 13 && widened["mode"] == "repeat" &&
                   widened["bay"].toInt() == 1 && widened["fixedStart"].toInt() == 5 &&
                   widened["fixedEnd"].toInt() == 5,
               "repeat the center of a named span");
    }
    auto cost = firstStep(options("Reduce material costs by 20%", ctx));
    expect(cost["percent"].toInt() == 20 && cost["metric"] == "cost", "budget target");
    auto survival =
        firstStep(options("Reduce survival material requirements by 25% while keeping the silhouette", ctx));
    expect(survival["op"] == "optimize" && survival["metric"] == "items" &&
               survival["percent"].toInt() == 25 && !survival.contains("linked") &&
               !survival.contains("from") && !survival.contains("to"),
           "item reduction");
    auto hollow = firstStep(options("Hollow the interior by 20%", ctx));
    expect(hollow["metric"] == "items" && hollow["percent"].toInt() == 20, "hollow interior");
    expect(firstStep(options("Inspect the build"))["op"] == "check", "inspect");
    auto route = firstStep(options("Trace a route from -5,1,2 to 4,5,8 without ladders"));
    expect(route["start"].toArray() == Array{-5, 1, 2} && route["finish"].toArray() == Array{4, 5, 8} &&
               !route["ladders"].toBool(),
           "explicit route");
    ctx["routes"] = Array{Object{{"name", "A1"}, {"start", Array{5, 1, 2}}, {"finish", Array{4, 5, 8}}}};
    expect(firstStep(options("Why can't I reach upstairs in A1?", ctx))["start"].toArray() == Array{5, 1, 2},
           "named route");
    ctx["district"] = Object{{"raise", 0}, {"street", 5}, {"floors", 2}, {"roof", "spruce"}};
    auto district = firstStep(options("Raise the quay by three, widen the street from five to nine, increase "
                                      "two floors to three and change spruce roofing to brick",
                                      ctx));
    expect(district["raise"].toInt() == 3 && district["street"].toInt() == 9 &&
               district["floors"].toInt() == 3 && district["roof"] == "brick",
           "waterfront");
    auto castles = options("Show three Japanese castle designs");
    expect(castles.size() == 3 && firstStep(castles, 2)["kind"] == "castle" &&
               firstStep(castles)["style"] == "japanese",
           "alternate designs");
    auto measured = firstStep(options("Build a 17 x 12 x 11 Nordic house with seed 42"));
    expect(assist::readBox(measured["area"]).size() == Pos(17, 12, 11) && measured["seed"].toInt() == 42,
           "size and seed on a blank site");
    auto market = firstStep(options("Build an oak market for twelve merchants"));
    expect(assist::readBox(market["area"]).size() == Pos(23, 7, 19), "market stall dimensions");
    Object notes{{"memory", Object{{"style", "Nordic timber"}, {"palette", "spruce_planks, stone_bricks"}}}};
    auto house = firstStep(options("Build a house", notes));
    expect(house["style"] == "nordic" && house["material"] == "spruce_planks" &&
               house["trim"] == "stone_bricks",
           "project memory");
    notes["referencePalette"] = Array{"red_terracotta", "bricks"};
    auto steps = options("Build a house with a garden", notes).at(0).toObject()["steps"].toArray();
    auto building = steps.at(0).toObject(), garden = steps.at(1).toObject();
    expect(steps.size() == 3 && building["material"] == "red_terracotta" && garden["kind"] == "garden" &&
               !assist::readBox(building["area"]).intersects(assist::readBox(garden["area"])) &&
               steps.at(2).toObject()["op"] == "check",
           "reference palette and multi-stage commission");
    for (QString text :
         {"", "Not sure", "Do not replace spruce stairs with oak stairs", "Make a sphere", "Trace a route"}) {
        bool bad = false;
        try {
            options(text, ctx);
        } catch (const std::exception &) {
            bad = true;
        }
        expect(bad, "unsupported request");
    }
    modelTests();
    modelReview(e);
}
