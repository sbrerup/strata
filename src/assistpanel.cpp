#include "assistpanel.h"
#include "assist.h"
#include "assistcodex.h"
#include "assistlive.h"
#include "assistread.h"
#include "assistplanner.h"
#include "editor.h"
#include "metadata.h"
#include "parts.h"
#include "planning.h"

namespace {
using Object = QJsonObject;
using Array = QJsonArray;
constexpr auto pendingKey = "AssistCommission";
template <class T> T *named(T *item, const QString &name) {
    item->setObjectName(name);
    return item;
}
QLabel *label(QString value = {}, QString id = {}) {
    auto l = named(new QLabel, id);
    l->setTextFormat(Qt::PlainText);
    l->setText(value);
    l->setWordWrap(true);
    l->setMinimumWidth(0);
    return l;
}
QPushButton *button(QString name, QString id = {}) {
    auto b = named(new QPushButton(name), id);
    b->setCursor(Qt::PointingHandCursor);
    b->setAutoDefault(false);
    return b;
}
QPlainTextEdit *editor(QString placeholder, QString id) {
    auto edit = named(new QPlainTextEdit, id);
    edit->setPlaceholderText(placeholder);
    edit->setTabChangesFocus(true);
    edit->setStyleSheet(
        "QPlainTextEdit{border:1px solid #394451;border-radius:6px;background:#13171c;"
        "padding:7px;selection-background-color:#336858}QPlainTextEdit:focus{border-color:#6de5c1}");
    return edit;
}
QString json(Object data) {
    return QString::fromUtf8(QJsonDocument(data).toJson());
}
QString name(QString id) {
    auto s = id.section(':', -1).replace('_', ' ');
    if (!s.isEmpty())
        s[0] = s[0].toUpper();
    return s;
}
QString location(QJsonValue v) {
    QStringList xyz;
    for (auto n : v.toArray())
        xyz << QString::number(n.toInt());
    return xyz.join(", ");
}
QStringList materialRows(const Object &items, int limit = 12) {
    QStringList keys = items.keys(), rows;
    std::stable_sort(keys.begin(), keys.end(),
                     [&](QString a, QString b) { return items[a].toInteger() > items[b].toInteger(); });
    for (auto k : keys.mid(0, limit))
        rows << QString("%1  ×  %2").arg(items[k].toInteger()).arg(name(k));
    if (keys.size() > limit)
        rows << QString("+ %1 more materials").arg(keys.size() - limit);
    return rows;
}

// Derive reference colors locally using the same materials the editor displays.
Array referencePalette(const QImage &image, Assets &assets) {
    QMap<QString, QColor> swatches;
    QStringList ids{"stone",           "stone_bricks",    "oak_planks",      "spruce_planks",
                    "birch_planks",    "dark_oak_planks", "cherry_planks",   "acacia_planks",
                    "mangrove_planks", "bricks",          "sandstone",       "deepslate_bricks",
                    "quartz_block",    "prismarine",      "dark_prismarine", "polished_andesite",
                    "calcite",         "terracotta"};
    for (auto key : blockRegistry().keys())
        if (key.endsWith("_concrete") || key.endsWith("_terracotta"))
            ids << key;
    for (auto id : ids) {
        auto icon = assets.icon(block(id)).toImage();
        auto color = icon.scaled(1, 1, Qt::IgnoreAspectRatio, Qt::SmoothTransformation).pixelColor(0, 0);
        if (color.alpha())
            swatches[id] = color;
    }
    auto scaled = image.scaled(48, 48, Qt::KeepAspectRatio, Qt::SmoothTransformation);
    QMap<QString, int> frequency;
    for (int y = 0; y < scaled.height(); y++)
        for (int x = 0; x < scaled.width(); x++) {
            auto c = scaled.pixelColor(x, y);
            if (c.alpha() < 100)
                continue;
            int best = INT_MAX;
            QString id;
            for (auto [key, sample] : swatches.asKeyValueRange()) {
                auto sq = [](int n) { return n * n; };
                int d = sq(c.red() - sample.red()) + sq(c.green() - sample.green()) +
                        sq(c.blue() - sample.blue());
                if (d < best) {
                    best = d;
                    id = key;
                }
            }
            if (!id.isEmpty())
                frequency[id]++;
        }
    auto keys = frequency.keys();
    std::stable_sort(keys.begin(), keys.end(),
                     [&](auto &a, auto &b) { return frequency.value(a) > frequency.value(b); });
    return Array::fromStringList(keys.mid(0, 3));
}

class Pending final : public QDialog {
  public:
    QLabel *message;
    Pending(QWidget *parent, QString title) : QDialog(parent) {
        setObjectName("assistPending");
        setWindowTitle("Strata Assist");
        setMinimumWidth(375);
        auto layout = new QVBoxLayout(this);
        message = label(title);
        layout->addWidget(message);
        auto bar = new QProgressBar;
        bar->setRange(0, 0);
        layout->addWidget(bar);
        auto stop = button("Cancel", "assistCancel");
        layout->addWidget(stop);
        connect(stop, &QPushButton::clicked, this, &QDialog::reject);
    }
};

QString planName(const Object &account) {
    auto plan = account["planType"].toString().simplified().left(30);
    return plan.isEmpty() || plan == "unknown" ? "ChatGPT" : "ChatGPT " + name(plan);
}

QString requestSummary(const QString &prompt, const Object &context, bool followup) {
    auto scope = context["scope"].toArray();
    QStringList lines{"Your request", prompt, "", "Project details",
                      context["title"].toString() +
                          QString("  ·  %1 blocks").arg(context["blocks"].toInteger())};
    if (scope.size() == 2)
        lines << QString("Coordinates  %1  →  %2").arg(location(scope.first()), location(scope.last()));
    QStringList parts;
    for (const auto &value : context["parts"].toArray()) {
        auto part = value.toObject();
        if (part["area"] == context["selection"])
            lines << "Selected part  ·  " + part["name"].toString();
        parts << part["name"].toString();
    }
    lines << QString("%1 named parts and links  ·  %2 material types")
                 .arg(parts.size())
                 .arg(context["materials"].toObject().size());
    if (!parts.isEmpty())
        lines << parts.mid(0, 4).join(", ") + (parts.size() > 4 ? "…" : "");
    lines << "Block counts, inventory, prices and protected areas";
    if (context.contains("selectionMap"))
        lines << "Selected cells · exact block states and layout";
    if (context.contains("district"))
        lines << "District settings and route endpoints";
    if (context.contains("referencePalette"))
        lines << "Palette from your reference image";
    const auto memory = context["memory"].toObject();
    QStringList notes;
    for (auto k : {"style", "palette", "brief", "decisions"})
        if (!memory[k].toString().isEmpty())
            notes << memory[k].toString();
    if (!notes.isEmpty())
        lines << "" << "Project notes" << notes;
    if (followup)
        lines << "" << "The previous proposal and its check results are included.";
    return lines.join('\n');
}

// Connect reads the Codex account only. A proposal always follows a separate request review.
Array callCodex(QWidget *parent, Object &account, Array input = {}, const World *project = nullptr) {
    const bool connecting = input.isEmpty();
    if (!connecting && account.isEmpty())
        fail("Reconnect Codex in Assist before sending a request.");
    QString answer, error;
    Object verified;
    Pending progress(parent, connecting ? "Connecting to Codex…" : "Waiting for Codex…");
    assist::CodexCall call(&progress);
    QTimer::singleShot(0, &progress, [&] {
        call.start(
            account, connecting ? QString{} : assist::plannerInstructions(), input,
            [&](Object identity, QString result, QString problem) {
                verified = identity;
                answer = result;
                error = problem;
                progress.accept();
            },
            [&](QString message) { progress.message->setText(message); }, project);
    });
    if (!progress.exec()) {
        call.cancel();
        return {};
    }
    account = verified;
    if (!error.isEmpty())
        fail(error);
    return connecting ? Array{} : assist::decodePlanText(answer, call.testedPlans());
}

struct Request {
    QString prompt;
    Object context;
    QImage reference;
    QString provider;
    Object &account;
    QNetworkAccessManager *transport = nullptr;
    const World *project = nullptr;
    bool remote() const { return provider != "offline"; }
    Array ask(QWidget *parent, const Object &previous = {}, const Object &report = {}) const {
        auto summary = context;
        if (!report.isEmpty())
            summary["previousReport"] = report;
        if (!remote())
            return assist::localPlans(prompt, summary, previous);
        const bool codex = provider == "codex";
        if (codex && account.isEmpty())
            fail("Connect Codex from Assist before requesting a refinement.");
        QDialog share(parent);
        share.setWindowTitle("Review model request");
        share.setObjectName("assistShare");
        share.resize(630, 555);
        auto l = new QVBoxLayout(&share);
        if (codex) {
            l->addWidget(label("Send to Codex   ·   " + planName(account), "heading"));
            // Missing display fields must stay absent for the account check before sending.
            QStringList identity{account.value("email").toString(),
                                 account.value("workspaceName").toString()};
            identity.removeAll("");
            if (!identity.isEmpty())
                l->addWidget(label(identity.join("   ·   "), "assistIdentity"));
            l->addWidget(label("This request uses your Codex allowance. Review the project details and any "
                               "attached image. You can inspect the proposal before applying it.",
                               "tiny"));
        } else {
            auto address = assist::modelUrl();
            l->addWidget(label(
                "Send to " +
                    address.toDisplayString(QUrl::RemoveUserInfo | QUrl::RemoveQuery | QUrl::RemoveFragment) +
                    "   ·   " + assist::modelName(),
                "heading"));
            l->addWidget(label("This provider will receive the project summary, your request and any image "
                               "shown here. Check the content before sending.",
                               "tiny"));
        }
        auto text = editor({}, "assistPayload");
        auto payload = json({{"prompt", prompt}, {"context", summary}, {"previous", previous}});
        QCheckBox *tools = nullptr;
        if (codex) {
            auto overview = requestSummary(prompt, summary, !previous.isEmpty());
            auto details = named(new QCheckBox("Show full request"), "assistFullRequest");
            l->addWidget(details);
            text->setPlainText(overview);
            QObject::connect(details, &QCheckBox::toggled, text, [text, overview, payload](bool full) {
                text->setPlainText(full ? payload : overview);
            });
        } else
            text->setPlainText(payload);
        text->setReadOnly(true);
        l->addWidget(text, 1);
        if (codex && project) {
            tools = named(new QCheckBox("Let Codex inspect geometry and test drafts for this request"),
                          "assistToolConsent");
            l->addWidget(tools);
            l->addWidget(
                label("Allows up to 8 extra calls to read block states, coordinates, survey geometry, "
                      "routes and check results across this project. Uses your Codex allowance. "
                      "No additional images or files are sent.",
                      "tiny"));
        }
        if (!reference.isNull()) {
            auto img = new QLabel;
            img->setPixmap(QPixmap::fromImage(
                reference.scaled(500, 145, Qt::KeepAspectRatio, Qt::SmoothTransformation)));
            l->addWidget(img, 0, Qt::AlignCenter);
        }
        auto actions = new QDialogButtonBox(QDialogButtonBox::Cancel);
        auto send = button(codex ? "Send to Codex" : "Send request", "export");
        actions->addButton(send, QDialogButtonBox::AcceptRole);
        actions->button(QDialogButtonBox::Cancel)->setDefault(true);
        l->addWidget(actions);
        QObject::connect(actions, &QDialogButtonBox::accepted, &share, &QDialog::accept);
        QObject::connect(actions, &QDialogButtonBox::rejected, &share, &QDialog::reject);
        if (!share.exec())
            return {};
        if (codex)
            return callCodex(parent, account, assist::plannerInput(prompt, summary, previous, reference),
                             tools && tools->isChecked() ? project : nullptr);
        Array plans;
        QString error;
        Pending progress(parent, "Waiting for the configured model…");
        QPointer<QNetworkReply> pending;
        QTimer::singleShot(0, &progress, [&] {
            pending = assist::requestPlans(
                &progress, prompt, summary, previous, reference,
                [&](Array options, QString message) {
                    plans = options;
                    error = message;
                    progress.accept();
                },
                transport);
        });
        if (!progress.exec()) {
            if (pending)
                pending->abort();
            return {};
        }
        if (!error.isEmpty())
            fail(error);
        return plans;
    }
};

QString summary(const assist::Preview &p) {
    auto r = p.report;
    QStringList lines;
    int index = 0;
    for (auto value : r["milestones"].toArray()) {
        auto m = value.toObject();
        auto op = m["op"].toString();
        QString heading = QString("%1.  ").arg(++index);
        auto step = p.plan["steps"].toArray().at(index - 1).toObject();
        if (op == "generate") {
            heading += "Build " + name(step["style"].toString()) + " " + m["kind"].toString();
            if (step.contains("material"))
                heading += " · " + name(step["material"].toString());
            lines << heading.simplified();
            if (m["kind"] == "roof")
                lines << "Replaces the whole roof box. The ridge can extend above it.";
            if (m["kind"] == "floor")
                lines << "Replaces the bottom layer only.";
        } else if (op == "detail") {
            if (m.contains("line"))
                lines << heading +
                             QString("Sign · %1 · line %2").arg(m["side"].toString()).arg(m["line"].toInt())
                      << QString("“%1” → “%2”").arg(m["before"].toString(), m["after"].toString());
            else
                lines << heading +
                             QString("%1 · slot %2").arg(name(m["item"].toString())).arg(m["slot"].toInt())
                      << QString("Stock · %1 → %2").arg(m["before"].toInt()).arg(m["after"].toInt());
        } else if (op == "draw" || op == "pattern") {
            if (op == "draw")
                heading += name(step["block"].toString()) + " · " +
                           step["shape"].toString(step.contains("points") ? "points" : "box");
            else
                heading += QString("Pattern · %1 layers").arg(step["layers"].toArray().size());
            lines << heading
                  << QString("%1 placed · %2 erased").arg(m["placed"].toInt()).arg(m["erased"].toInt());
            if (step["overwrite"].toBool())
                lines << "Replaces occupied cells.";
            if (m.contains("part"))
                lines << "New part · " + m["part"].toString();
        } else if (op == "copy" || op == "radial" || op == "transform") {
            if (op == "transform")
                lines << heading + QString("Move %1 blocks").arg(m["moved"].toInteger());
            else
                lines << heading + (op == "copy" ? (m["count"].toInt() == 1
                                                        ? "1 copy"
                                                        : QString("%1 copies").arg(m["count"].toInt()))
                                                 : QString("Radial · %1 positions").arg(m["count"].toInt()));
            if (step.contains("mirror"))
                lines << "Mirror " + step["mirror"].toString().toUpper();
            if (step["turns"].toInt())
                lines << QString("Rotate %1° clockwise").arg(90 * step["turns"].toInt());
            if (m.contains("part"))
                lines << "Linked to " + m["part"].toString();
            auto box = m["destination"].toArray();
            lines << "Destination · " + location(box.at(0)) + " → " + location(box.at(1));
        } else if (op == "mix") {
            lines << heading + "Mix " + name(step["from"].toString())
                  << QString("%1 changed · %2 skipped")
                         .arg(m["changed"].toInteger())
                         .arg(m["skipped"].toInteger());
            int i = 0;
            for (auto v : step["palette"].toArray())
                lines << QString("%1 × %2")
                             .arg(m["counts"].toArray().at(i++).toInteger())
                             .arg(name(v.toString()));
        } else if (m["metric"] == "items") {
            lines << heading + "Hollow enclosed solids"
                  << QString("Items %1 → %2 · %3% saved\n%4% target %5")
                         .arg(m["beforeItems"].toInteger())
                         .arg(m["afterItems"].toInteger())
                         .arg(m["savingsPercent"].toDouble(), 0, 'f', 1)
                         .arg(m["targetPercent"].toInt())
                         .arg(m["targetMet"].toBool() ? "met" : "missed");
        } else if (op == "replace" || op == "optimize") {
            lines << heading + name(m["from"].toString()) + " → " + name(m["to"].toString());
            lines << QString("%1 in source · %2 in copies · %3 skipped")
                         .arg(m["source"].toInt())
                         .arg(m["linked"].toInt())
                         .arg(m["skipped"].toInt());
            if (op == "optimize")
                lines << QString("Selection cost %1 → %2 · %3% saved\n%4% target %5")
                             .arg(m["beforeCost"].toDouble())
                             .arg(m["afterCost"].toDouble())
                             .arg(m["savingsPercent"].toDouble(), 0, 'f', 1)
                             .arg(m["targetPercent"].toInt())
                             .arg(m["targetMet"].toBool() ? "met" : "missed");
        } else if (op == "resize") {
            lines << heading + "Resize to " + dims(assist::readBox(m["after"]).size());
            for (auto link : m["links"].toArray())
                lines << link.toString();
        } else if (op == "district") {
            lines << heading + QString("Waterfront · %1 entrances · %2 crossings")
                                   .arg(m["entrances"].toInt())
                                   .arg(m["crossings"].toInt());
            lines << QString("%1 preserved · %2 excavated · %3 conflicts")
                         .arg(m["preserved"].toInt())
                         .arg(m["excavation"].toInt())
                         .arg(m["conflicts"].toInt());
        } else if (op == "route") {
            lines << heading + (m["reachable"].toBool() ? "Route found" : "Route blocked");
            if (m["reachable"].toBool())
                lines << QString("%1 horizontal steps · %2 ladder steps · %3 uncertain")
                             .arg(m["horizontal"].toInt())
                             .arg(m["vertical"].toInt())
                             .arg(m["uncertain"].toInt());
            if (!m["reason"].toString().isEmpty())
                lines << m["reason"].toString();
            if (m.contains("obstacle"))
                lines << (m["protected"].toBool() ? "Protected cell at " : "Obstacle at ") +
                             location(m["obstacle"]);
        } else {
            lines << heading + QString("Checked %1 design blocks · %2 findings")
                                   .arg(m["checked"].toInteger())
                                   .arg(m["issues"].toInteger());
            for (auto issue : m["findings"].toArray())
                lines << location(issue.toObject()["position"]) + "   " +
                             issue.toObject()["reason"].toString();
            lines << materialRows(m["inventory"].toObject(), 6);
        }
        if (step["linked"].toBool() && (op == "draw" || op == "pattern" || op == "mix")) {
            lines << QString("%1 cells updated in linked copies").arg(m["linked"].toInteger());
            if (m.contains("skipped_copies")) {
                lines << QString("Skipped %1 whole copies for this step").arg(m["skipped_copies"].toInt());
                for (auto conflict : m["conflicts"].toArray()) {
                    auto info = conflict.toObject();
                    lines << location(info["at"]) + " · " + info["reason"].toString();
                }
            }
        }
        auto b = m["area"].toArray();
        if (op == "detail")
            lines << location(m["at"]);
        else if (b.size() == 2)
            lines << (m.contains("destination") ? "Source · " : QString()) + location(b.first()) + "  →  " +
                         location(b.last());
        lines << "";
    }
    if (p.editable) {
        lines << QString("Project checks · %1 findings").arg(r["issues"].toInteger());
        for (auto issue : r["findings"].toArray())
            lines << location(issue.toObject()["position"]) + "   " + issue.toObject()["reason"].toString();
        if (r["changedIntent"].toInteger())
            lines << QString("%1 changed clear instructions").arg(r["changedIntent"].toInteger());
        if (r["partsChanged"].toBool())
            lines << "Named parts or links change";
        if (r["objectsChanged"].toBool())
            lines << "Objects change";
        if (r.contains("siteTotals")) {
            auto totals = r["siteTotals"].toObject();
            lines << QString("Whole site · %1 replacements · %2 excavations")
                         .arg(totals["replacements"].toInteger())
                         .arg(totals["excavation"].toInteger());
        }
        if (!r["requiredItems"].toObject().isEmpty())
            lines << "" << "Items for changed blocks" << materialRows(r["requiredItems"].toObject());
        if (!r["removedItems"].toObject().isEmpty())
            lines << "" << "Displaced materials" << materialRows(r["removedItems"].toObject());
        if (!r["requiredItems"].toObject().isEmpty() || !r["removedItems"].toObject().isEmpty())
            lines << "" << QString("Estimated block cost change %1 units").arg(r["costChange"].toDouble())
                  << "Unpriced items cost one unit.";
        if (r.contains("stock_delta"))
            lines << "" << "Stock change · separate from building materials"
                  << materialRows(r["stock_delta"].toObject());
    }
    return lines.join('\n');
}

class Review final : public QDialog {
    Editor &e;
    Request request;
    World display;
    View *view = nullptr;
    Array plans;
    QComboBox *options = named(new QComboBox, "assistAlternatives");
    QHBoxLayout *comparisons = new QHBoxLayout;
    QList<QPushButton *> cards;
    QComboBox *stage = named(new QComboBox, "assistStage");
    QCheckBox *linked = named(new QCheckBox("Include linked copies"), "assistLinked");
    QCheckBox *modelReview = named(new QCheckBox("Send two preview angles with refinement"), "assistAngles");
    QCheckBox *keep = named(new QCheckBox("Save remaining steps in project"), "assistKeep");
    QLineEdit *followup = named(new QLineEdit, "assistFollowup");
    QLabel *question = label({}, "assistQuestion"), *impact = label({}, "assistImpact"),
           *hint = label({}, "tiny");
    QPlainTextEdit *details = editor({}, "assistFindings");
    QPushButton *apply = button("Apply", "assistApply"), *refine = button("Refine", "assistRefine");
    QPushButton *copyPlan = button("Copy plan", "assistCopyPlan");
    QButtonGroup *views = new QButtonGroup(this);
    int linkIndex = -1;
    Box frame;
    // Keep comparison tiles cheap. Larger sites and multi-step plans are evaluated on selection.
    void updateCard(int index, const assist::Preview &p) {
        auto b = cards.at(index);
        auto step = p.report["milestones"].toArray().first().toObject();
        auto title = p.plan["title"].toString("Proposal").simplified();
        if (step["op"] == "replace") {
            title = name(step["to"].toString());
            b->setIcon(e.assets.icon(block(step["to"].toString())));
            b->setIconSize({42, 42});
        } else {
            title.remove(QRegularExpression("^Castle with "));
            if (!title.isEmpty())
                title[0] = title[0].toUpper();
            b->setIcon(QPixmap::fromImage(assist::render(e.assets, p.model, p.extent, 2, {164, 124})));
            b->setIconSize({82, 62});
        }
        auto total = p.report["added"].toInteger() + p.report["replaced"].toInteger() +
                     p.report["removed"].toInteger();
        b->setToolTip(title);
        b->setText(b->fontMetrics().elidedText(title, Qt::ElideRight, 130).replace("&", "&&") +
                   QString("\n%1 changes").arg(total));
    }
    void hideCards() {
        for (auto card : cards) {
            comparisons->removeWidget(card);
            card->hide();
            card->deleteLater();
        }
        cards.clear();
        options->show();
    }
    void compareOptions() {
        if (plans.size() < 2 || !draft || e.w.count > 25000 || siteContext(e.w) || width() < 1090 ||
            height() < 640)
            return;
        try {
            for (auto entry : plans) {
                auto steps = entry.toObject()["steps"].toArray();
                if (steps.size() != 1)
                    return;
                auto step = steps.first().toObject();
                if (step["op"] == "replace")
                    continue;
                if (step["op"] != "generate" || step.contains("part"))
                    return;
                auto area =
                    step.contains("area") ? assist::readBox(step["area"]) : e.w.selection.value_or(Box{});
                if (area.valid() && glm::any(glm::greaterThan(area.size(), Pos(48))))
                    return;
            }
            for (int i = 0; i < plans.size(); i++) {
                auto b = button({}, "assistOption" + QString::number(i));
                cards << b;
                comparisons->addWidget(b, 1);
                b->setCheckable(true);
                b->setChecked(!i);
                b->setFixedHeight(76);
                b->setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Fixed);
                b->setStyleSheet(
                    "QPushButton{padding:4px;text-align:center;border-radius:6px;}"
                    "QPushButton:checked{background:#193933;border:1px solid #65e4bc;color:#8ef3d4}");
                connect(b, &QPushButton::clicked, this, [this, i, b] {
                    b->setChecked(true);
                    options->setCurrentIndex(i);
                });
                if (!i)
                    updateCard(i, *draft);
                else
                    updateCard(i, assist::preview(e.w, plans.at(i).toObject()));
            }
            options->hide();
        } catch (const std::exception &) {
            // An invalid alternative must still be available for correction in the list.
            hideCards();
        }
    }
    Object selected() const {
        auto plan = plans.at(options->currentIndex()).toObject();
        auto steps = plan["steps"].toArray();
        if (stage->currentIndex() > 0)
            while (steps.size() > stage->currentIndex())
                steps.removeLast();
        plan["steps"] = steps;
        return plan;
    }
    void showView(bool fit) {
        if (!draft || !view)
            return;
        bool before = views->checkedId() == 0;
        bool highlight = views->checkedId() == 2;
        display = metadata::snapshot(before ? e.w : draft->model);
        view->syncSurvey();
        view->rebuild = view->lightDirty = true;
        view->peerCells.clear();
        view->peerClashes.clear();
        view->clearRoute();
        if (highlight) {
            for (auto p : draft->changed)
                (display.get(p) ? view->peerCells : view->peerClashes).append(p);
        }
        if (!before && !draft->routes.isEmpty()) {
            const auto &r = draft->routes.last();
            view->routePath = r.path;
            view->routeObstacle = r.obstacle;
            view->routeUncertain = r.uncertain;
        }
        if (fit && frame.valid()) {
            display.selection = frame;
            view->fit(false);
            display.selection.reset();
        }
        hint->setText(highlight ? QString("Blue outlines mark additions or replacements. Red marks removals. "
                                          "Showing %1 changed cells.")
                                      .arg(draft->changed.size())
                                : "Drag to orbit   ·   Middle drag to pan   ·   Scroll to zoom");
        view->update();
    }
    void calculate() {
        draft.reset();
        keep->hide();
        apply->setEnabled(false);
        copyPlan->setEnabled(false);
        copyPlan->setText("Copy plan");
        linked->hide();
        modelReview->hide();
        for (auto b : views->buttons())
            b->setEnabled(false);
        if (view)
            view->hide();
        try {
            auto plan = selected();
            draft = assist::preview(e.w, plan);
            auto steps = plan["steps"].toArray();
            linkIndex = -1;
            for (int i = 0; i < steps.size(); i++) {
                const int copies = draft->linkedCopies.value(i);
                if (copies > 0) {
                    linkIndex = i;
                    QSignalBlocker guard(linked);
                    linked->setText(QString("Include %1 linked copies · step %2").arg(copies).arg(i + 1));
                    linked->setChecked(steps[i].toObject()["linked"].toBool());
                    linked->show();
                    break;
                }
            }
            auto &r = draft->report;
            auto n = r["added"].toInteger() + r["replaced"].toInteger() + r["removed"].toInteger();
            impact->setText(draft->editable ? QString("%1 added   ·   %2 replaced   ·   %3 removed")
                                                  .arg(r["added"].toInteger())
                                                  .arg(r["replaced"].toInteger())
                                                  .arg(r["removed"].toInteger())
                                            : "Inspection only · project unchanged");
            const bool detailsOnly = n && n == r["data_only"].toInt();
            if (detailsOnly)
                impact->setText(n == 1 ? "Detail changes in 1 block"
                                       : QString("Detail changes in %1 blocks").arg(n));
            details->setPlainText(summary(*draft));
            keep->setVisible(draft->editable && !remaining().isEmpty());
            frame = draft->extent;
            if (!draft->routes.isEmpty()) {
                const auto &route = draft->routes.last();
                for (auto p : route.path)
                    frame.add(p);
                if (route.obstacle)
                    frame.add(*route.obstacle);
            }
            if (!frame.valid())
                frame = e.w.selection.value_or(e.v->visibleBounds());
            auto scope = e.v->visibleBounds();
            if (draft->editable && scope.valid() && scope.volume() < 10 * qMax(1., frame.volume())) {
                frame.add(scope.lo);
                frame.add(scope.hi);
            }
            if (frame.valid() && frame.size().y == 1)
                frame.hi.y += 1;
            for (auto b : views->buttons())
                b->setEnabled(draft->editable || views->id(b) == 1);
            views->button(1)->setChecked(true);
            if (view)
                view->show();
            showView(true);
            modelReview->setVisible(request.remote() && draft->editable);
            auto action = draft->routes.empty() ? QString("Done") : QString("Show route in editor");
            if (detailsOnly)
                action = "Apply detail changes";
            else if (draft->editable)
                action = n == 0   ? QString("Apply change")
                         : n == 1 ? QString("Apply 1 block change")
                                  : QString("Apply %1 block changes").arg(n);
            apply->setText(action);
            apply->setEnabled(true);
            copyPlan->setEnabled(true);
        } catch (const std::exception &ex) {
            draft.reset();
            impact->setText("This option needs a revision");
            details->setPlainText(QString::fromUtf8(ex.what()));
            hint->setText("Try another option or refine the request.");
        }
    }
    void select() {
        QSignalBlocker block(stage);
        for (int i = 0; i < cards.size(); i++)
            cards[i]->setChecked(i == options->currentIndex());
        auto steps = plans.at(options->currentIndex()).toObject()["steps"].toArray();
        stage->clear();
        stage->addItem(QString("All %1 steps").arg(steps.size()));
        for (int i = 0; i + 1 < steps.size() && i < 12; i++)
            stage->addItem(QString("Through step %1").arg(i + 1));
        stage->setVisible(steps.size() > 1);
        calculate();
    }
    void setPlans(Array list) {
        QSignalBlocker block(options);
        hideCards();
        plans = list;
        options->clear();
        int i = 0;
        for (auto value : list) {
            auto title = value.toObject()["title"].toString("Proposal").simplified().left(80);
            options->addItem(QString("%1   %2").arg(++i).arg(title));
        }
        question->setText(request.prompt.simplified().left(220));
        select();
        compareOptions();
    }
    void revise() {
        try {
            auto next = request;
            next.prompt = followup->text().trimmed();
            if (next.prompt.isEmpty())
                fail("Enter a refinement first.");
            if (modelReview->isVisible() && modelReview->isChecked() && draft) {
                QImage pair(1024, 390, QImage::Format_RGB32);
                QPainter painter(&pair);
                for (int i = 0; i < 2; i++)
                    painter.drawImage(QRect(i * 512, 0, 512, 390),
                                      assist::render(e.assets, draft->model, frame, 1 + 2 * i, {512, 390}));
                painter.end();
                next.reference = pair;
                next.context["imageDescription"] = "Two opposing views of the proposed design. Review "
                                                   "geometry and the check report before revising.";
            }
            auto results =
                !next.remote() && draft && draft->editable
                    ? assist::followupPlans(next.prompt, draft->model, selected())
                    : next.ask(this, selected(),
                               draft ? draft->report
                                     : Object{{"validationError", details->toPlainText().left(1024)}});
            if (results.isEmpty())
                return;
            request.prompt = next.prompt;
            followup->clear();
            setPlans(results);
        } catch (const std::exception &ex) {
            impact->setText(QString::fromUtf8(ex.what()));
        }
    }
    void editSteps() {
        QDialog d(this);
        d.setWindowTitle("Edit proposal steps");
        d.resize(580, 525);
        auto l = new QVBoxLayout(&d);
        auto text = editor({}, "assistSteps");
        text->setPlainText(json(plans.at(options->currentIndex()).toObject()));
        l->addWidget(text, 1);
        auto message = label("Previewing rechecks the entire plan against the original project.", "tiny");
        l->addWidget(message);
        auto actions = new QDialogButtonBox(QDialogButtonBox::Cancel);
        actions->addButton(button("Recalculate", "export"), QDialogButtonBox::AcceptRole);
        l->addWidget(actions);
        connect(actions, &QDialogButtonBox::rejected, &d, &QDialog::reject);
        connect(actions, &QDialogButtonBox::accepted, &d, [&] {
            try {
                auto bytes = text->toPlainText().toUtf8();
                if (bytes.size() > 65536)
                    fail("Use a plan under 64 KiB.");
                auto plan = QJsonDocument::fromJson(bytes).object();
                assist::preview(e.w, plan);
                plans[options->currentIndex()] = plan;
                options->setItemText(options->currentIndex(), plan["title"].toString("Edited plan").left(80));
                d.accept();
            } catch (const std::exception &ex) {
                message->setText(QString::fromUtf8(ex.what()));
            }
        });
        if (d.exec()) {
            hideCards();
            select();
        }
    }

  public:
    std::optional<assist::Preview> draft;
    Object remaining() const {
        if (stage->currentIndex() <= 0)
            return {};
        auto steps = plans.at(options->currentIndex()).toObject()["steps"].toArray();
        Array next;
        bool edits = false;
        for (int i = stage->currentIndex(); i < steps.size(); i++) {
            auto s = steps.at(i).toObject();
            if (s["op"] != "route" && s["op"] != "check")
                edits = true;
            if (!s.contains("area") && !s.contains("part") && !s.contains("points") && !s.contains("at") &&
                s["op"] != "district" && s["op"] != "pattern" &&
                !(s["op"] == "route" && s.contains("name")) && e.w.selection)
                s["area"] = assist::bounds(*e.w.selection);
            next.append(s);
        }
        return edits ? Object{{"title", "Continue commission"}, {"steps", next}} : Object{};
    }
    QByteArray savedSteps() const {
        if (!keep->isChecked() || keep->isHidden() || remaining().isEmpty())
            return {};
        auto bytes = QJsonDocument(remaining()).toJson(QJsonDocument::Compact);
        if (bytes.size() > 65536)
            fail("Use a smaller plan before saving remaining steps.");
        return bytes;
    }
    Review(Editor &editor, Request req, Array list) : QDialog(&editor), e(editor), request(std::move(req)) {
        setWindowTitle("Strata Assist · Review proposal");
        setObjectName("assistReview");
        resize(qMin(e.width() - 40, 1240), qMin(e.height() - 64, 800));
        auto outer = new QHBoxLayout(this);
        outer->setContentsMargins(0, 0, 0, 0);
        outer->setSpacing(0);
        auto leftPanel = new QWidget;
        auto left = new QVBoxLayout(leftPanel);
        left->setContentsMargins(12, 12, 12, 12);
        outer->addWidget(leftPanel, 1);
        auto bar = new QHBoxLayout;
        left->addLayout(bar);
        for (auto title : {"Before", "Preview", "Changes"}) {
            auto b = button(title, "assist" + QString(title));
            b->setCheckable(true);
            views->addButton(b, views->buttons().size());
            bar->addWidget(b);
        }
        views->button(1)->setChecked(true);
        bar->addStretch();
        auto fit = button("Frame", "assistFrame");
        bar->addWidget(fit);
        connect(fit, &QPushButton::clicked, this, [this] { showView(true); });
        connect(views, &QButtonGroup::idClicked, this, [this] { showView(false); });
        if (QGuiApplication::platformName() != "offscreen") {
            view = new View(display, e.assets);
            view->setObjectName("assistViewport");
            view->mouseSensitivity = e.v->mouseSensitivity;
            view->setTool(Tool::Hand);
            view->night = e.v->night;
            view->shadows = e.v->shadows;
            if (!e.w.count && !siteContext(e.w))
                view->angle(-2.62f, .49f);
            else
                view->angle(e.v->yaw, e.v->pitch);
            view->changed = [] {};
            left->addWidget(view, 1);
        } else
            left->addStretch();
        left->addWidget(hint);
        left->addLayout(comparisons);
        auto side = named(new QFrame, "side");
        side->setFixedWidth(360);
        outer->addWidget(side);
        auto right = new QVBoxLayout(side);
        right->setContentsMargins(16, 16, 16, 16);
        right->setSpacing(10);
        auto heading = new QHBoxLayout;
        heading->addWidget(label("Review proposal", "heading"), 1);
        heading->addWidget(copyPlan);
        right->addLayout(heading);
        copyPlan->setToolTip("Copy the reviewed steps as reusable JSON. No changes are applied.");
        connect(copyPlan, &QPushButton::clicked, this, [this] {
            if (!draft)
                return;
            auto data = QJsonDocument(draft->plan).toJson(QJsonDocument::Compact);
            QApplication::clipboard()->setText(QString::fromUtf8(data));
            copyPlan->setText("Copied");
            QTimer::singleShot(1800, copyPlan, [this] { copyPlan->setText("Copy plan"); });
        });
        right->addWidget(question);
        options->setSizeAdjustPolicy(QComboBox::AdjustToMinimumContentsLengthWithIcon);
        options->setMinimumContentsLength(12);
        right->addWidget(options);
        auto more = new QHBoxLayout;
        right->addLayout(more);
        more->addWidget(stage, 1);
        auto edit = button("Edit steps…", "assistEdit");
        more->addWidget(edit);
        keep->setChecked(true);
        right->addWidget(keep);
        right->addWidget(linked);
        right->addWidget(impact);
        impact->setStyleSheet("color:#6de5c1;font-weight:600");
        details->setReadOnly(true);
        details->setMinimumHeight(98);
        right->addWidget(details, 1);
        followup->setPlaceholderText("Try another variation…");
        auto adjust = new QHBoxLayout;
        adjust->addWidget(followup, 1);
        adjust->addWidget(refine);
        right->addWidget(modelReview);
        right->addLayout(adjust);
        auto bottom = new QHBoxLayout;
        auto cancel = button("Discard", "assistDiscard");
        bottom->addWidget(cancel);
        apply->setStyleSheet("QPushButton:enabled{color:#102d27;background:#65e4bc;border-color:#7af1cb;font-"
                             "weight:700;padding:8px}");
        bottom->addWidget(apply, 1);
        right->addLayout(bottom);
        connect(options, &QComboBox::currentIndexChanged, this, [this] { select(); });
        connect(stage, &QComboBox::currentIndexChanged, this, [this] { calculate(); });
        connect(linked, &QCheckBox::toggled, this, [this](bool on) {
            if (linkIndex < 0)
                return;
            auto i = options->currentIndex();
            auto plan = plans.at(i).toObject();
            auto steps = plan["steps"].toArray();
            auto item = steps.at(linkIndex).toObject();
            item["linked"] = on;
            steps[linkIndex] = item;
            plan["steps"] = steps;
            plans[i] = plan;
            calculate();
            if (!cards.isEmpty()) {
                if (draft)
                    updateCard(i, *draft);
                else
                    hideCards();
            }
        });
        connect(refine, &QPushButton::clicked, this, [this] { revise(); });
        connect(followup, &QLineEdit::returnPressed, this, [this] { revise(); });
        connect(edit, &QPushButton::clicked, this, [this] { editSteps(); });
        connect(cancel, &QPushButton::clicked, this, &QDialog::reject);
        connect(apply, &QPushButton::clicked, this, &QDialog::accept);
        setPlans(list);
        QTimer::singleShot(0, this, [this] { showView(true); });
    }
    ~Review() override { delete view; }
};
} // namespace

AssistPanel::AssistPanel(Editor &editorWindow, QNetworkAccessManager *network)
    : e(editorWindow), transport(network) {
    auto outer = new QVBoxLayout(this);
    outer->setContentsMargins(0, 0, 0, 0);
    auto scroll = new QScrollArea;
    scroll->setFrameShape(QFrame::NoFrame);
    scroll->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
    scroll->setWidgetResizable(true);
    auto content = new QWidget;
    content->setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Preferred);
    scroll->setWidget(content);
    outer->addWidget(scroll);
    auto layout = new QVBoxLayout(content);
    layout->setContentsMargins(15, 9, 15, 14);
    layout->setSpacing(10);
    auto top = new QHBoxLayout;
    top->addWidget(label("Strata Assist", "heading"), 1);
    auto memory = button("Project notes", "assistMemory");
    top->addWidget(memory);
    layout->addLayout(top);
    scope = label({}, "tiny");
    layout->addWidget(scope);
    local = new assist::LocalAgent(e, this);
    localReview = button("Review agent proposal…", "assistLocalReview");
    localReview->setStyleSheet("color:#6de5c1;font-weight:600");
    localReview->hide();
    layout->addWidget(localReview);
    connect(localReview, &QPushButton::clicked, this, [this] { run(Source::Agent); });
    local->changed = [this] {
        updateLocal();
        if (local->ready())
            e.notify("Agent proposal ready   ·   Ctrl+K to review");
    };
    prompt = editor("Describe a change or ask about the build…", "assistPrompt");
    prompt->setMinimumHeight(86);
    prompt->setMaximumHeight(160);
    layout->addWidget(prompt, 1);
    auto row = new QHBoxLayout;
    provider = named(new QComboBox, "assistProvider");
    provider->addItem("Codex", "codex");
    provider->addItem("Custom endpoint", "endpoint");
    provider->addItem("Offline commands", "offline");
    provider->setToolTip("Choose how Strata plans edits. Each model request requires your approval.");
    row->addWidget(provider, 1);
    settings = button({}, "assistSettings");
    settings->setIcon(icon("settings"));
    settings->setAccessibleName("Model settings");
    settings->setToolTip("Configure a local or hosted AI model for this session");
    row->addWidget(settings);
    connect(settings, &QPushButton::clicked, this, [this] {
        if (assist::configureModel(&e)) {
            bool ready = !assist::modelName().isEmpty() && !assist::modelUrl().isEmpty();
            status->setText(ready ? "Model · " + assist::modelName().left(70) : "No endpoint configured.");
        }
    });
    auto attach = button("Image…", "assistImage");
    row->addWidget(attach);
    layout->addLayout(row);
    auto accountRow = new QHBoxLayout;
    connected = label({}, "assistConnected");
    connected->setStyleSheet("color:#6de5c1");
    disconnectCodex = button("Disconnect", "assistDisconnect");
    disconnectCodex->setToolTip("Disconnect Strata and keep Codex signed in on this computer.");
    connect(disconnectCodex, &QPushButton::clicked, this, [this] {
        codexAccount = {};
        status->clear();
        updateProvider();
    });
    accountRow->addWidget(connected, 1);
    accountRow->addWidget(disconnectCodex);
    layout->addLayout(accountRow);
    auto imageRow = new QHBoxLayout;
    referenceLabel = label({}, "tiny");
    clearImage = button("Remove", "assistRemove");
    imageRow->addWidget(referenceLabel, 1);
    imageRow->addWidget(clearImage);
    layout->addLayout(imageRow);
    go = button({}, "assistRun");
    go->setStyleSheet("QPushButton{background:#65e4bc;border-color:#7af1cb;color:#102d27;font-weight:700;"
                      "padding:9px;}QPushButton:hover{background:#84eeca}");
    layout->addWidget(go);
    resume = button("Continue commission…", "assistResume");
    resume->hide();
    layout->addWidget(resume);
    connect(resume, &QPushButton::clicked, this, [this] { run(Source::Resume); });
    status = label({}, "assistStatus");
    status->setTextInteractionFlags(Qt::TextSelectableByMouse);
    layout->addWidget(status);
    layout->addSpacing(4);
    layout->addWidget(label("Try a request", "heading"));
    for (int i = 0; i < 3; i++) {
        auto example = button({}, "assistExample" + QString::number(i));
        example->setStyleSheet("text-align:left;padding:7px 10px");
        examples << example;
        layout->addWidget(example);
        connect(example, &QPushButton::clicked, this, [this, example] {
            prompt->setPlainText(example->toolTip());
            prompt->setFocus();
        });
    }
    layout->addStretch();
    explain = label({}, "tiny");
    layout->addWidget(explain);
    localSettings = button("Local agent…", "assistLocalSettings");
    localSettings->setToolTip("Let a local agent inspect this open project and submit a draft for review");
    layout->addWidget(localSettings);
    connect(localSettings, &QPushButton::clicked, this, &AssistPanel::localAgent);
    connect(provider, &QComboBox::currentIndexChanged, this, [this] {
        status->clear();
        updateProvider();
    });
    connect(memory, &QPushButton::clicked, this, [this] { editMemory(); });
    connect(attach, &QPushButton::clicked, this, [this] { loadReference(); });
    connect(clearImage, &QPushButton::clicked, this, [this] {
        reference = {};
        palette = {};
        referenceLabel->hide();
        clearImage->hide();
    });
    connect(go, &QPushButton::clicked, this, [this] { run(); });
    auto shortcut = new QShortcut(QKeySequence("Ctrl+Return"), prompt);
    shortcut->setContext(Qt::WidgetShortcut);
    connect(shortcut, &QShortcut::activated, this, [this] { run(); });
    reset();
}

void AssistPanel::updateProvider() {
    const auto id = provider->currentData().toString();
    const bool codex = id == "codex", linked = codex && !codexAccount.isEmpty();
    settings->setVisible(id == "endpoint");
    connected->setVisible(linked);
    disconnectCodex->setVisible(linked);
    connected->setText(linked ? planName(codexAccount) : QString());
    go->setText(codex && !linked ? "Connect Codex" : "Preview proposal");
    if (codex)
        explain->setText(linked ? "Ctrl+Enter to preview. Review what you send to Codex and approve any "
                                  "changes in 3D."
                                : "Use Codex with your ChatGPT plan. Connect with your existing sign-in or "
                                  "sign in through your browser. No API key needed.");
    else
        explain->setText(
            id == "endpoint"
                ? "Review the project summary and any attached image before sending them to your model."
                : "Type a command or paste a JSON plan. Ctrl+Enter previews it locally. Each accepted "
                  "proposal is one undo step.");
}

void AssistPanel::reset() {
    local->stop();
    updateLocal();
    prompt->clear();
    status->clear();
    reference = {};
    palette = {};
    referenceLabel->hide();
    clearImage->hide();
    updateProvider();
}
void AssistPanel::open() {
    e.sidebarPages->setCurrentWidget(this);
    e.blocksTab->setChecked(false);
    e.partsTab->setChecked(false);
    e.assistTab->setChecked(true);
    refresh();
    prompt->setFocus();
}
void AssistPanel::refresh() {
    if (local->active())
        updateLocal();
    if (e.sidebarPages->currentWidget() != this)
        return;
    auto &w = e.w;
    resume->setVisible(w.extensions.contains(pendingKey));
    auto b = w.selection.value_or(Box{});
    int part = b.valid() ? sourcePart(w, b) : -1;
    auto partName = part >= 0 ? w.parts.at(part).name : "Selection";
    scope->setText(b.valid()                   ? partName + "   ·   " + dims(b.size())
                   : w.count || siteContext(w) ? "Whole project · select a region to edit"
                                               : "Blank site · structures start at 0, 0, 0");
    auto example = [this](int i, QString title, QString query) {
        examples.at(i)->setText(title);
        examples.at(i)->setToolTip(query);
    };
    example(0, "Check the build", "Check the build");
    example(1, "Widen the selection", "Widen by 2 along X");
    example(2, "Reduce cost by 25%", "Reduce cost by 25%");
    if (w.extensions.contains("Waterfront")) {
        example(1, "Trace access to A1", "Why can’t I reach upstairs in A1?");
        example(2, "Revise the Waterfront",
                "Raise the quay by three, widen the street to nine, increase to three floors and use brick "
                "roofing");
    } else if (std::ranges::any_of(w.parts, [](const Part &p) { return p.name == "Road and parapets"; })) {
        example(1, "Widen the linked road", "Widen Road and parapets by 2 along Z, repeat center");
        example(2, "Change the road surface",
                "Replace polished andesite with stone bricks in Road and parapets");
    } else if (!b.valid() &&
               std::ranges::any_of(w.parts, [](const Part &p) { return p.name == "Tower roof and flag"; })) {
        example(1, "Change the mill flag", "Replace red wool with blue wool in Tower roof and flag");
        example(2, "Check the gallery route", "Route from -5,6,2 to -5,11,1");
    } else if (part >= 0 && !w.parts.at(part).copies.isEmpty()) {
        if (partName.contains("Roof", Qt::CaseInsensitive)) {
            example(0, "Lighten the linked roof", "Make the whole roof lighter. Keep the ridge and pitch.");
            example(1, "Try a darker roof", "Make the whole roof darker");
            example(2, "Check the selection", "Check the build");
        } else {
            example(1, "Widen this part", "Widen by 2 along X");
        }
    } else if (!w.count && !siteContext(w)) {
        example(0, "Compare three Japanese castles", "Show three Japanese castle designs");
        example(1, "Build a house with gardens", "Build a Nordic house with a garden");
        example(2, "Design a marketplace", "Show three market variations");
    } else if (b.valid() && b.size().y == 1) {
        example(1, "Compare floor patterns", "Show three floor designs");
        example(2, "Try three entrances", "Show three entrance designs");
    }
}
void AssistPanel::loadReference() {
    // Qt reads WebP only with its optional image formats installed.
    const QString webp = QImageReader::supportedImageFormats().contains("webp") ? " *.webp" : "";
    auto path = QFileDialog::getOpenFileName(this, "Choose a design reference", {},
                                             "Images (*.png *.jpg *.jpeg" + webp + ")");
    if (path.isEmpty())
        return;
    try {
        QImageReader reader(path);
        reader.setAutoTransform(true);
        auto size = reader.size();
        if (!size.isValid() || qint64(size.width()) * size.height() > 64000000)
            fail("Choose an image of up to 64 megapixels.");
        if (size.width() > 1024 || size.height() > 1024)
            reader.setScaledSize(size.scaled(1024, 1024, Qt::KeepAspectRatio).expandedTo({1, 1}));
        auto image = reader.read();
        if (image.isNull())
            fail("The reference image could not be opened.");
        palette = referencePalette(image, e.assets);
        reference = image;
        QStringList colors;
        for (auto id : palette)
            colors << name(id.toString());
        referenceLabel->setText("Reference · " + colors.join(", "));
        referenceLabel->show();
        clearImage->show();
        status->clear();
    } catch (const std::exception &ex) {
        status->setText(QString::fromUtf8(ex.what()));
    }
}
void AssistPanel::editMemory() {
    QDialog d(&e);
    d.setObjectName("assistNotes");
    d.setWindowTitle("Assist · Project notes");
    d.resize(590, 530);
    auto l = new QVBoxLayout(&d);
    l->addWidget(label("Saved in this project. Offline commands use the style and palette. A configured "
                       "model can also use your brief and decisions.",
                       "tiny"));
    auto form = new QFormLayout;
    form->setFieldGrowthPolicy(QFormLayout::AllNonFixedFieldsGrow);
    l->addLayout(form, 1);
    auto data = assist::memory(e.w);
    auto style = named(new QLineEdit(data["style"].toString()), "assistStyle");
    style->setPlaceholderText("Nordic, Japanese, medieval, modern…");
    auto colors = named(new QLineEdit(data["palette"].toString()), "assistPalette");
    colors->setPlaceholderText("oak_planks, stone_bricks");
    auto brief = editor("Design goals and client requirements", "assistBrief");
    auto notes = editor("Keep the west courtyard open…", "assistDecisions");
    brief->setPlainText(data["brief"].toString());
    notes->setPlainText(data["decisions"].toString());
    auto price = editor("One per line, for example spruce_stairs=3", "assistPrices");
    QStringList rows;
    auto stored = e.w.extensions.value("UnitPrices");
    for (const auto &[id, v] : stored.fields)
        if (v.type == 6)
            rows << id + "=" + QString::number(v.asDouble(), 'g', 16);
    price->setPlainText(rows.join('\n'));
    form->addRow("Style", style);
    form->addRow("Material palette", colors);
    form->addRow("Client brief", brief);
    form->addRow("Decisions", notes);
    form->addRow("Item prices", price);
    auto info = label("Prices are shared with Compare alternatives. Unpriced items cost one unit.", "tiny");
    l->addWidget(info);
    auto actions = new QDialogButtonBox(QDialogButtonBox::Cancel | QDialogButtonBox::Save);
    l->addWidget(actions);
    connect(actions, &QDialogButtonBox::rejected, &d, &QDialog::reject);
    connect(actions, &QDialogButtonBox::accepted, &d, [&] {
        try {
            Object next{{"style", style->text()},
                        {"palette", colors->text()},
                        {"brief", brief->toPlainText()},
                        {"decisions", notes->toPlainText()}};
            Tag items;
            for (auto row : price->toPlainText().split('\n', Qt::SkipEmptyParts)) {
                if (row.trimmed().isEmpty())
                    continue;
                auto id = row.section('=', 0, 0).trimmed();
                if (!id.contains(':'))
                    id.prepend("minecraft:");
                bool ok = false;
                double n = row.section('=', 1).trimmed().toDouble(&ok);
                if (!ok || !id.startsWith("minecraft:") || id.size() <= 10 || id.size() > 160 ||
                    !std::isfinite(n) || n < 0 || n > 1000000)
                    fail("Use item=price, with a price between 0 and 1,000,000.");
                items[id] = Tag::dbl(n);
            }
            auto check = metadata::snapshot(e.w);
            assist::setMemory(check, next);
            e.apply("Assist project notes", [&] {
                assist::setMemory(e.w, next);
                if (items.fields.empty())
                    e.w.extensions.remove("UnitPrices");
                else
                    e.w.extensions["UnitPrices"] = items;
            });
            d.accept();
        } catch (const std::exception &ex) {
            info->setText(QString::fromUtf8(ex.what()));
        }
    });
    d.exec();
}
void AssistPanel::run(Source source, QString filePlan) {
    const bool agent = source == Source::Agent, continuing = source == Source::Resume;
    const bool fromFile = source == Source::File;
    auto refreshConnection = qScopeGuard([this, agent] {
        if (agent)
            local->finishReview();
        updateProvider();
        updateLocal();
    });
    try {
        status->clear();
        if (e.w.active)
            fail("Finish the current edit first.");
        auto id = agent || fromFile ? QString("offline") : provider->currentData().toString();
        if (!continuing && id == "codex" && codexAccount.isEmpty()) {
            callCodex(this, codexAccount);
            if (!codexAccount.isEmpty())
                prompt->setFocus();
            return;
        }
        Request req{prompt->toPlainText().trimmed(),
                    assist::context(e.w),
                    reference,
                    id,
                    codexAccount,
                    transport,
                    &e.w};
        if (req.remote() && e.w.selection && e.w.selection->volume() <= 512) {
            try {
                auto map = assist::readRegion(e.w, *e.w.selection, {});
                if (QJsonDocument(map).toJson(QJsonDocument::Compact).size() <= 4096)
                    req.context["selectionMap"] = map;
            } catch (const std::runtime_error &) {
                // Very wide or varied selections can still use the material summary.
            }
        }
        if (agent) {
            req.prompt = "Local agent proposal · " + e.w.title.left(100);
            req.reference = {};
        } else if (fromFile) {
            req.prompt = filePlan.trimmed();
            req.reference = {};
            if (!req.prompt.startsWith('{'))
                fail("Choose a JSON object containing a steps array.");
        } else if (continuing)
            req.prompt = "Review remaining steps against the current project.";
        if (req.prompt.isEmpty())
            fail("Describe an edit or choose an example.");
        if (!continuing && id == "endpoint" &&
            (assist::modelName().isEmpty() || assist::modelUrl().isEmpty())) {
            if (!assist::configureModel(&e))
                return;
            if (assist::modelName().isEmpty() || assist::modelUrl().isEmpty())
                fail("Choose a model and endpoint or use offline commands.");
        }
        if (!palette.isEmpty())
            req.context["referencePalette"] = palette;
        Array list;
        if (agent)
            list.append(local->takeProposal());
        else if (continuing) {
            auto saved = e.w.extensions.value(pendingKey).bytes;
            if (saved.isEmpty() || saved.size() > 65536)
                fail("Invalid saved commission.");
            list.append(QJsonDocument::fromJson(saved).object());
        } else
            list = req.ask(this);
        if (list.isEmpty())
            return;
        if (!req.remote() && req.prompt.startsWith('{'))
            req.prompt = "Local plan · " + list.first().toObject()["title"].toString("Review changes");
        Review d(e, req, list);
        if (!d.exec() || !d.draft)
            return;
        auto &proposal = *d.draft;
        if (proposal.editable) {
            auto rev = e.w.revision;
            auto saved = d.savedSteps();
            if (!continuing && !saved.isEmpty() && e.w.extensions.contains(pendingKey) &&
                QMessageBox::question(
                    this, "Continue later", "Replace the remaining steps of the previous commission?",
                    QMessageBox::Yes | QMessageBox::Cancel, QMessageBox::Cancel) != QMessageBox::Yes)
                return;
            e.apply("Assist · " + proposal.plan["title"].toString("Proposal").left(80), [&] {
                assist::accept(e.w, proposal);
                if (!saved.isEmpty())
                    e.w.extensions[pendingKey] = metadata::blob(saved);
                else if (continuing)
                    e.w.extensions.remove(pendingKey);
            });
            if (e.w.revision == rev)
                return;
            if (agent)
                local->finishReview(&proposal, proposal.plan != list.first().toObject());
            status->setText("Applied in one edit. Use Ctrl+Z in the viewport to undo.");
            QScopedValueRollback selection(e.w.selection);
            if (proposal.extent.valid())
                e.w.selection = proposal.extent;
            if (!proposal.baseline.count && !siteContext(e.w)) {
                e.w.selection.reset();
                e.v->angle(-2.62f, .49f);
            }
            e.v->fit(false);
            e.v->setFocus();
        }
        if (!proposal.routes.isEmpty())
            showRoute(e, proposal.routes.last());
    } catch (const std::exception &ex) {
        status->setText(QString::fromUtf8(ex.what()));
    }
}

void AssistPanel::updateLocal() {
    local->invalidateIfChanged();
    localReview->setVisible(local->ready());
    localSettings->setText(local->active() ? "Local agent · Sharing…" : "Local agent…");
    if (e.assistTab && parentWidget()) {
        e.assistTab->setText(local->active() ? " Assist •" : " Assist");
        e.assistTab->setToolTip(local->active() ? "Sharing this project · Plan → Local agent to stop"
                                                : "Strata Assist  ·  Ctrl+K");
    }
}

void AssistPanel::reviewFile(const QString &path) {
    if (e.w.active || e.play.active()) {
        e.notify("Finish the current edit or Play session before reviewing a plan.");
        return;
    }
    open();
    QFile file(path);
    if (!QFileInfo(file).isFile() || !file.open(QIODevice::ReadOnly) || file.size() > assist::maxRequest) {
        status->setText("Choose a readable JSON plan of up to one MiB.");
        return;
    }
    auto bytes = file.read(assist::maxRequest + 1);
    if (bytes.isEmpty() || bytes.size() > assist::maxRequest || file.error() != QFileDevice::NoError) {
        status->setText("Unable to read a complete plan from this file.");
        return;
    }
    run(Source::File, QString::fromUtf8(assist::utf8(bytes)));
}

void AssistPanel::localAgent() {
    QDialog d(&e);
    d.setObjectName("assistLocal");
    d.setWindowTitle("Strata Assist · Local agent");
    d.setFixedWidth(555);
    auto layout = new QVBoxLayout(&d);
    layout->setContentsMargins(22, 18, 22, 18);
    layout->setSpacing(12);
    auto title = new QHBoxLayout;
    auto heading = label({}, "heading");
    auto toggle = button({}, "assistLocalToggle");
    title->addWidget(heading, 1);
    title->addWidget(toggle);
    layout->addLayout(title);
    layout->addWidget(label(
        "An agent with the session code can read this project, including unsaved edits, "
        "notes, furnishings, survey blocks and images. Its client may share these with a model provider. "
        "Only connect a client you trust."));
    auto config = named(new QWidget, "assistLocalConfig");
    auto body = new QVBoxLayout(config);
    body->setContentsMargins(0, 0, 0, 0);
    body->addWidget(label("Run this command to inspect the open project. Keep the code private.", "tiny"));
    auto command = named(new QLineEdit, "assistLocalCommand");
    command->setReadOnly(true);
    command->setAccessibleName("Local agent command with private session code");
    auto row = new QHBoxLayout;
    auto copy = button("Copy command", "assistLocalCopy");
    row->addWidget(command, 1);
    row->addWidget(copy);
    body->addLayout(row);
    layout->addWidget(config);
#ifdef Q_OS_WIN
    const QString terminal = "PowerShell";
#else
    const QString terminal = "a terminal";
#endif
    layout->addWidget(label("Set up your client once with its command or the MCP JSON.", "tiny"));
    auto connectRow = new QHBoxLayout;
    auto claude = button("Copy Claude Code setup", "assistLocalClaude");
    claude->setToolTip("Copy a command to register this editor with Claude Code. Run it once in " +
                       terminal + ".");
    auto codex = button("Copy Codex setup", "assistLocalCodex");
    codex->setToolTip("Copy a command to register this editor with Codex CLI. Run it once in " + terminal +
                      ".");
    auto mcp = button("Copy MCP config", "assistLocalMcp");
    mcp->setToolTip("Copy JSON for clients that use mcpServers.");
    auto pair = button("Copy pairing code", "assistLocalPair");
    connectRow->addWidget(claude);
    connectRow->addWidget(codex);
    connectRow->addWidget(mcp);
    layout->addLayout(connectRow);
    auto pairRow = new QHBoxLayout;
    pairRow->addWidget(label("Then give it a one-use pairing code for this project. The code expires after "
                             "two minutes.",
                             "tiny"),
                       1);
    pairRow->addWidget(pair);
    layout->addLayout(pairRow);
    auto lifetime = label({}, "tiny");
    layout->addWidget(lifetime);
    auto status = label({}, "assistLocalStatus");
    status->setStyleSheet("color:#75d9bb");
    status->setVisible(false);
    layout->addWidget(status);
    auto line = new QFrame;
    line->setFixedHeight(1);
    line->setStyleSheet("background:#394451");
    layout->addWidget(line);
    auto offline = new QHBoxLayout;
    auto note = label(
        "Open a JSON plan for review without sharing. You can also drop a .plan.json file onto the editor.",
        "tiny");
    offline->addWidget(note, 1);
    auto fromFile = button("Review plan file…", "assistLocalFile");
    fromFile->setToolTip("Recalculate a plan against this project. No connection needed.");
    offline->addWidget(fromFile);
    layout->addLayout(offline);
    auto bottom = new QHBoxLayout;
    QString planPath;
    auto close = button("Done", "assistLocalDone");
    close->setDefault(true);
    bottom->addWidget(label("You review and apply each proposal in Assist.", "tiny"), 1);
    bottom->addWidget(close);
    layout->addLayout(bottom);
    auto refresh = [&] {
        bool on = local->active();
        auto title = heading->fontMetrics().elidedText(e.w.title.simplified(), Qt::ElideRight, 260);
        heading->setText((on ? "Sharing · " : "Sharing off · ") + title);
        heading->setStyleSheet(on ? "color:#75d9bb" : "");
        config->setVisible(on);
        pair->setEnabled(on);
        toggle->setText(on ? "Stop sharing" : "Start sharing");
        lifetime->setText(on ? "Sharing stays on after closing this dialog. Stop sharing here, switch "
                               "projects or close Strata to end the session."
                             : "Starting a session creates a new code for this project only.");
        status->setVisible(false);
        command->setText(local->inspectCommand());
        command->setCursorPosition(0);
        updateLocal();
        d.adjustSize();
    };
    auto feedback = [&](const QString &message) {
        status->setText(message);
        status->setVisible(true);
        d.adjustSize();
    };
    connect(copy, &QPushButton::clicked, &d, [&] {
        QApplication::clipboard()->setText(command->text());
        feedback("Command copied. Open Assist with Ctrl+K to review proposals.");
    });
    connect(claude, &QPushButton::clicked, &d, [&] {
        QApplication::clipboard()->setText(assist::editorClaudeSetup());
        feedback("Command copied. Run it once in " + terminal +
                 " to add strata_editor to Claude Code. New sessions can use it.");
    });
    connect(codex, &QPushButton::clicked, &d, [&] {
        QApplication::clipboard()->setText(assist::editorCodexSetup());
        feedback("Command copied. Run it once in " + terminal +
                 " to add strata_editor to your Codex settings.");
    });
    connect(mcp, &QPushButton::clicked, &d, [&] {
        QApplication::clipboard()->setText(json(assist::editorMcpConfig()));
        feedback("Reusable MCP configuration copied. It contains no session code.");
    });
    connect(pair, &QPushButton::clicked, &d, [&] {
        QApplication::clipboard()->setText(local->invite());
        feedback("Pairing code copied. Ask your client to use connect_editor with this code.");
    });
    connect(close, &QPushButton::clicked, &d, &QDialog::accept);
    connect(fromFile, &QPushButton::clicked, &d, [&] {
        planPath = QFileDialog::getOpenFileName(&d, "Review local plan", {}, "JSON plans (*.json)");
        if (!planPath.isEmpty())
            d.accept();
    });
    connect(toggle, &QPushButton::clicked, &d, [&] {
        try {
            if (local->active())
                local->stop();
            else
                local->start();
            refresh();
        } catch (const std::exception &ex) {
            feedback(QString::fromUtf8(ex.what()));
        }
    });
    refresh();
    close->setFocus();
    if (d.exec() && !planPath.isEmpty())
        reviewFile(planPath);
}
