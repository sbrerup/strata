#include "style.h"
#include "assistpanel.h"
#include "district.h"
#include "reconcile.h"
#include "team.h"
#include "terrain.h"
#include "alternatives.h"
#include "architecture.h"
#include "revisions.h"
#include "phases.h"
#include "modeling.h"
#include "detailpanel.h"
#include "editor.h"
#include "placement.h"
#include "details.h"
#include "parts.h"
#include "partspanel.h"
#include "planning.h"
#include "layers.h"
#include "mix.h"
#include "radial.h"
#include "palettes.h"
#include "tutorial.h"
namespace {
const QStringList keys = {"select", "hand", "build",    "erase",  "paint", "pick",    "fill",
                          "line",   "box",  "cylinder", "sphere", "paste", "settings"};
const QStringList toolNames = {"Select", "Orbit", "Build",    "Erase",  "Paint", "Pick",  "Fill",
                               "Line",   "Box",   "Cylinder", "Sphere", "Paste", "Detail"};
const QString letters = "VHBEPIKLUCOTJ";
const QStringList hints = {"Select two opposite corners",
                           "Drag to orbit the build",
                           "Right-click to place, left-click to break",
                           "Remove blocks",
                           "Change the material of existing blocks",
                           "Sample a block and its state",
                           "Replace connected matching blocks",
                           "Draw between two points",
                           "Build a rectangular volume",
                           "Build an elliptical cylinder",
                           "Build an ellipsoid",
                           "Place the clipboard",
                           "Inspect or drag furniture"};
const QString accent = "#6de5c1", muted = "#9ca7b6";
constexpr int minSensitivity = 10, maxSensitivity = 150;
constexpr auto sensitivityKey = "camera/mouseSensitivity";
constexpr auto speedKey = "camera/flightSpeed", fovKey = "camera/fieldOfView";
constexpr auto cameraKey = "camera/mode";
const QString filters = "Strata and Minecraft files (*.strata *.litematic *.bp);;Strata projects "
                        "(*.strata);;Litematica (*.litematic);;Axiom blueprints (*.bp)";
QString number(qint64 n) {
    return QLocale(QLocale::English).toString(n);
}
void documentCaption(Editor &e) {
    auto suffix = e.modified() ? "  •" : "";
    int room = e.centralWidget()->width() - 938;
    if (e.centralWidget()->width() < 1090)
        room += 78; // The wordmark collapses before the document name.
    e.doc->setText(" " +
                   e.doc->fontMetrics().elidedText(e.w.title, Qt::ElideMiddle, std::clamp(room, 55, 260)) +
                   suffix);
    e.doc->setToolTip(e.w.title + (e.modified() ? "  ·  Unsaved changes" : "") + "\nEdit project details");
    e.doc->setAccessibleName("Project details · " + e.w.title);
}
template <class T> T *named(T *w, QString n) {
    w->setObjectName(n);
    return w;
}
QLabel *label(QString text, QString name = "") {
    return named(new QLabel(text), name);
}
QFrame *panel(QString n) {
    return named(new QFrame, n);
}
template <class L> L *makeLayout(QWidget *parent = nullptr, int gap = 0, int pad = 0) {
    auto l = new L(parent);
    l->setContentsMargins(pad, pad, pad, pad);
    l->setSpacing(gap);
    return l;
}
QHBoxLayout *row(QVBoxLayout *l, int gap = 8) {
    auto r = makeLayout<QHBoxLayout>(nullptr, gap);
    l->addLayout(r);
    return r;
}
void sep(QBoxLayout *l) {
    auto bar = panel("divider");
    if (l->direction() == QBoxLayout::LeftToRight)
        bar->setFixedWidth(1);
    else
        bar->setFixedHeight(1);
    l->addWidget(bar);
}
QPushButton *button(QString title, std::function<void()> fn = {}, QString glyph = {}, QString name = {}) {
    auto b = named(new QPushButton(title), name);
    if (!glyph.isEmpty())
        b->setIcon(icon(glyph, name == "export" ? "#102d27" : "#c7cfd9"));
    if (fn)
        QObject::connect(b, &QPushButton::clicked, b, fn);
    b->setFocusPolicy(Qt::TabFocus);
    b->setCursor(Qt::PointingHandCursor);
    return b;
}
QToolButton *action(QString glyph, QString tip, std::function<void()> fn, QString name = "plain",
                    int size = 18) {
    auto b = named(new QToolButton, name);
    b->setIcon(icon(glyph));
    b->setIconSize({size, size});
    b->setToolTip(tip);
    b->setAccessibleName(tip.section("  ·", 0, 0).section('\n', 0, 0));
    b->setCursor(Qt::PointingHandCursor);
    b->setFocusPolicy(Qt::TabFocus);
    b->setFixedSize(size + 16, size + 16);
    QObject::connect(b, &QToolButton::clicked, b, fn);
    return b;
}
void addMenu(QPushButton *b, QMenu *m) {
    QObject::connect(b, &QPushButton::clicked, m,
                     [b, m] { m->popup(b->mapToGlobal(QPoint(0, b->height() + 4))); });
}
QSpinBox *spin(int lo, int hi, int value, std::function<void(int)> fn = {}) {
    auto s = new QSpinBox;
    s->setRange(lo, hi);
    s->setValue(value);
    s->setAlignment(Qt::AlignCenter);
    s->setKeyboardTracking(false);
    if (fn)
        QObject::connect(s, &QSpinBox::valueChanged, s, fn);
    return s;
}
QLabel *glyph(QString key, int size = 16, QString color = muted) {
    auto l = new QLabel;
    l->setPixmap(icon(key, color).pixmap(size, size));
    return l;
}
void clearLayout(QLayout *l) {
    while (auto child = l->takeAt(0)) {
        if (child->widget()) {
            child->widget()->hide();
            child->widget()->deleteLater();
        }
        if (child->layout())
            clearLayout(child->layout());
        delete child;
    }
}
QString display(Id id) {
    return base(nameOf(id)).section(':', -1);
}
void dialogBtns(QDialog &d, QVBoxLayout *l, QString text = "Apply") {
    auto r = row(l);
    r->addStretch();
    r->addWidget(button("Cancel", [&] { d.reject(); }));
    auto ok = button(text, [&] { d.accept(); }, {}, "export");
    ok->setDefault(true);
    r->addWidget(ok);
}
void warning(QWidget *p, QString text) {
    QMessageBox::warning(p, "Strata", text);
}
// Selection commands have an explicit 3D scope. Inspect only modified sections
// so the visibility check stays local even in a very sparse project.
bool confirmHidden(Editor &editor) {
    auto &w = editor.w;
    auto v = editor.v;
    if (!v->cut || !w.active)
        return true;
    int y = v->planeOrigin.y;
    qint64 hidden = 0;
    for (const auto &[key, before] : w.active->changes) {
        int bottom = key.y * 16;
        if (bottom + 15 <= y)
            continue;
        auto it = w.chunks.find(key);
        auto now = it == w.chunks.end() ? nullptr : it->second.get();
        int first = std::max(0, y + 1 - bottom) * 256;
        for (int i = first; i < 4096; ++i) {
            if ((before ? before->cells[i] : 0) != (now ? now->cells[i] : 0))
                ++hidden;
            else if ((before && before->tiles.contains(i)) || (now && now->tiles.contains(i))) {
                if (!now || !before || !now->tiles.contains(i) || !before->tiles.contains(i) ||
                    encode(now->tiles.at(i)) != encode(before->tiles.at(i)))
                    ++hidden;
            }
        }
    }
    if (!hidden)
        return true;
    QMessageBox box(QMessageBox::Question, "Hidden layers",
                    QString("This edit changes %1 hidden blocks above Y %2.").arg(number(hidden)).arg(y),
                    QMessageBox::Cancel, &editor);
    box.setObjectName("hiddenEditDialog");
    auto apply = box.addButton("Apply and show all", QMessageBox::AcceptRole);
    box.setDefaultButton(QMessageBox::Cancel);
    box.exec();
    if (box.clickedButton() != apply)
        return false;
    v->layer(y, false);
    return true;
}
} // namespace
std::unique_ptr<QSettings> userSettings(bool testing) {
    if (!testing)
        return std::make_unique<QSettings>();
    static QTemporaryDir temp;
    if (!temp.isValid())
        return {};
    return std::make_unique<QSettings>(temp.filePath("settings.ini"), QSettings::IniFormat);
}
QString Editor::currentToolName() const {
    return toolNames.at(int(v->tool));
}

Editor::Editor(bool test) : testing(test) {
    setWindowIcon(logo());
    setAcceptDrops(true);
    setMinimumSize(980, 670);
    resize(1520, 970);
    auto root = panel("root");
    setCentralWidget(root);
    v = new View(w, assets);
    if (!testing) {
        QSettings settings;
        auto read = [&](QString key, int &value, int low, int high) {
            int saved = settings.value(key, value).toInt();
            if (saved >= low && saved <= high)
                value = saved;
        };
        read(sensitivityKey, v->mouseSensitivity, minSensitivity, maxSensitivity);
        read(speedKey, v->flightSpeed, 1, View::maxFlightSpeed);
        read(fovKey, v->fieldOfView, View::minFieldOfView, View::maxFieldOfView);
        auto mode = settings.value(cameraKey).toString();
        v->ortho = mode == "orthographic";
        v->freeCam = !v->ortho && mode != "perspective";
    }
    v->setAccessibleName("Build viewport");
    v->setAccessibleDescription(
        "In Build, left-click to break, right-click to place and middle-drag to turn. "
        "Press F1 for controls.");
    auto main = makeLayout<QVBoxLayout>(root);
    header(main);
    sep(main);
    auto body = row(main, 0);
    main->setStretchFactor(body, 1);
    rail(body);
    sep(body);
    body->addWidget(v, 1);
    sidebar(body);
    sep(main);
    bottom(main);
    overlays();
    connect(&peerTimer, &QTimer::timeout, this, [this] { syncDraft(*this); });
    v->commitEdit = [this] { finishEdit(); };
    v->playImpact = [this](Id material, bool remove) { audio.play(material, remove); };
    v->changed = [this] { updateUi(true); };
    v->hoverChanged = [this] {
        position->setText(
            v->over
                ? QString("X   %1      Y   %2      Z   %3").arg(v->focus.x).arg(v->focus.y).arg(v->focus.z)
                : "X   —      Y   —      Z   —");
        QString action;
        if (v->dragging)
            action = "Release to finish     Esc cancels";
        else if (v->tool == Tool::Build)
            action = v->freeCam ? "Left   Break      Right   Place      Middle drag   Look"
                                : "Left   Break      Right   Place      Middle drag   Orbit";
        else if (v->over && v->tool == Tool::Paste)
            action = "R   Rotate     X / Z   Mirror     Esc   Done";
        else if (v->over && v->tool == Tool::Select)
            action = v->anchor ? "Choose opposite corner     Esc   Cancel"
                               : "Click first corner     N   Exact bounds";
        else if (v->freeCam)
            action = "Right drag   Look      WASD   Fly      Space / Shift   Up / down";
        else
            action = "Right drag   Orbit       Middle drag   Pan       Scroll   Zoom";
        if (navigation->text() != action)
            navigation->setText(action);
        auto name = v->over && v->hit.found ? pretty(v->visibleBlock(v->hit.p)) : QString();
        int room = centralWidget()->width() - 181 - position->sizeHint().width() -
                   navigation->sizeHint().width() - count->sizeHint().width() - extent->sizeHint().width();
        info->setText(info->fontMetrics().elidedText(name, Qt::ElideRight, std::max(0, room)));
        info->setToolTip(name);
    };
    v->picked = [this](Id id) {
        use(resolvedState(id));
        if (v->tool == Tool::Pick)
            chooseTool(Tool::Build);
        notify("Sampled   ·   " + pretty(id));
    };
    v->message = [this](QString s) { notify(s); };
    v->inspectDetail = [this](int i, Pos at) { showDetailPanel(*this, i, at); };
    toastTimer.setSingleShot(true);
    connect(&toastTimer, &QTimer::timeout, toast, &QWidget::hide);
    shortcuts();
    qApp->installEventFilter(this);
    load(sample());
    if (!testing)
        recovery = std::make_unique<Recovery>(*this, Recovery::location());
    use(hotbar->items[0]);
    filter();
    chooseTool(Tool::Build);
}
void Editor::showSensitivity() {
    QDialog d(this);
    if (testing)
        d.setAttribute(Qt::WA_DontShowOnScreen);
    d.setWindowTitle("Camera settings");
    auto layout = makeLayout<QVBoxLayout>(&d, 12, 18);
    auto setting = [&](QString title, QString name, int min, int max, int value, QString suffix,
                       QString hint) {
        layout->addWidget(label(title, "heading"));
        auto controls = row(layout, 14);
        auto slider = new QSlider(Qt::Horizontal);
        slider->setAccessibleName(title);
        slider->setRange(min, max);
        slider->setValue(value);
        slider->setMinimumWidth(260);
        controls->addWidget(slider, 1);
        auto field = named(spin(min, max, value), name);
        field->setAccessibleName(title);
        field->setSuffix(suffix);
        field->setFixedWidth(118);
        controls->addWidget(field);
        connect(slider, &QSlider::valueChanged, field, &QSpinBox::setValue);
        connect(field, &QSpinBox::valueChanged, slider, &QSlider::setValue);
        layout->addWidget(label(hint, "muted"));
        return field;
    };
    auto percent = setting("Mouse sensitivity", "mouseSensitivity", minSensitivity, maxSensitivity,
                           v->mouseSensitivity, "%", "Turn speed in orbit, Free cam and Play.");
    auto speed = setting("Free cam speed", "flightSpeed", 1, View::maxFlightSpeed, v->flightSpeed,
                         " blocks/s", "Hold Ctrl and scroll to adjust speed in the viewport.");
    auto fov = setting("Field of view", "fieldOfView", View::minFieldOfView, View::maxFieldOfView,
                       v->fieldOfView, "°", "Lower angles make blocks look larger in Free cam and Play.");
    auto buttons = new QDialogButtonBox(QDialogButtonBox::Cancel);
    auto reset = buttons->addButton("Reset defaults", QDialogButtonBox::ResetRole);
    auto apply = buttons->addButton("Apply", QDialogButtonBox::AcceptRole);
    apply->setObjectName("export");
    connect(reset, &QPushButton::clicked, &d, [=] {
        percent->setValue(View::defaultSensitivity);
        speed->setValue(View::defaultFlightSpeed);
        fov->setValue(View::defaultFieldOfView);
    });
    connect(buttons, &QDialogButtonBox::accepted, &d, &QDialog::accept);
    connect(buttons, &QDialogButtonBox::rejected, &d, &QDialog::reject);
    layout->addWidget(buttons);
    apply->setDefault(true);
    percent->setFocus();
    if (d.exec() == QDialog::Accepted) {
        v->mouseSensitivity = percent->value();
        v->flightSpeed = speed->value();
        v->fieldOfView = fov->value();
        v->speedChanged();
        if (!testing) {
            QSettings settings;
            settings.setValue(sensitivityKey, v->mouseSensitivity);
            settings.setValue(fovKey, v->fieldOfView);
        }
        v->refreshHover();
        v->update();
    }
}
void Editor::header(QVBoxLayout *main) {
    auto bar = panel("header");
    bar->setFixedHeight(58);
    main->addWidget(bar);
    auto r = makeLayout<QHBoxLayout>(bar, 5);
    r->setContentsMargins(18, 11, 16, 11);
    auto mark = new QLabel;
    mark->setPixmap(logo().pixmap(26, 26));
    r->addWidget(mark);
    r->addSpacing(3);
    auto brand = label("Strata", "wordmark");
    r->addWidget(brand);
    r->addSpacing(12);
    sep(r);
    r->addSpacing(8);
    auto menu = [&](QString text) {
        auto b = button(text, {}, {}, "flat");
        auto m = new QMenu(text, b);
        b->setShortcut(QKeySequence("Alt+" + text.left(1)));
        b->setToolTip(text + "   ·   Alt+" + text.left(1));
        addMenu(b, m);
        r->addWidget(b);
        return m;
    };
    auto file = menu("File"), edit = menu("Edit"), build = menu("Build"), plan = menu("Plan"),
         view = menu("View"), help = menu("Help");
    file->addAction("New project\tCtrl+N", [this] {
        if (confirm())
            load(World{});
    });
    file->addAction("Open…\tCtrl+O", [this] { open(); });
    file->addAction("Insert as clipboard…", [this] { open({}, true); });
    auto examples = file->addMenu("Open example");
    auto example = [&](QString title, QString key, World (*create)(), float yaw, float pitch,
                       bool approvedView = false) {
        auto action = examples->addAction(title, [this, create, yaw, pitch, approvedView] {
            if (!confirm())
                return;
            try {
                load(create());
                if (approvedView)
                    recallView(*this, approvedRevision(w));
                else
                    v->angle(yaw, pitch);
                v->fit(false);
                for (int i = 0; i < w.parts.size(); ++i)
                    if (!w.parts.at(i).copies.empty()) {
                        showParts();
                        partsPanel->choose(i);
                        break;
                    }
            } catch (const std::exception &error) {
                warning(this, error.what());
            }
        });
        action->setObjectName(key);
    };
    example(
        "Gabled Cottage  ·  Linked roof", "exampleCottage",
        [] { return loadFile(":/examples/Gabled Cottage.strata"); }, -1.f, .42f);
    example(
        "Assist Castle  ·  Linked towers", "exampleAssist",
        [] { return loadFile(":/examples/Assist Castle.strata"); }, -2.62f, .49f);
    example(
        "Four Lanterns Court  ·  Linked arches", "exampleCourt",
        [] { return loadFile(":/examples/Four Lanterns Court.strata"); }, -2.50f, .53f);
    example("Suncrest Viaduct  ·  Repeated spans", "exampleViaduct", viaduct, .40f, .29f);
    example(
        "Furnished Shop  ·  Two crews", "exampleShop",
        [] { return loadFile(":/examples/Furnished Shop.strata"); }, 0.f, 0.f, true);
    example("Briarwind Mill  ·  Full site", "exampleMill", sample, .57f, .47f);
    example(
        "Waterfront  ·  40 buildings", "exampleWaterfront",
        [] { return loadFile(":/trials/waterfront.strata"); }, -2.65f, .50f);
    file->addSeparator();
    file->addAction("Save project\tCtrl+S", [this] { save(); });
    file->addAction("Save project as…\tCtrl+Shift+S", [this] { save(true); });
    file->addAction("Project details…", [this] { showProperties(); });
    file->addSeparator();
    file->addAction("Quit\tCtrl+Q", [this] { close(); });
    auto undoAction = edit->addAction(icon("undo"), "Undo", [this] { undo(); });
    auto redoAction = edit->addAction(icon("redo"), "Redo", [this] { undo(true); });
    connect(edit, &QMenu::aboutToShow, this, [this, undoAction, redoAction] {
        undoAction->setEnabled(!w.history.empty());
        redoAction->setEnabled(!w.future.empty());
        undoAction->setText("Undo " + (w.history.empty() ? QString() : w.history.back().name) + "\tCtrl+Z");
        redoAction->setText("Redo " + (w.future.empty() ? QString() : w.future.back().name) +
                            "\tCtrl+Shift+Z");
    });
    auto needSelection = [this](QMenu *menu, QAction *command) {
        command->setToolTip("Select a region with V or set its bounds with N");
        connect(menu, &QMenu::aboutToShow, this,
                [this, command] { command->setEnabled(w.selection.has_value()); });
    };
    edit->addSeparator();
    edit->addAction("Select all\tCtrl+A", [this] { setSelection(selectionBounds(w)); });
    edit->addAction("Selection bounds…\tN", [this] { showSelection(); });
    needSelection(edit, edit->addAction("Move by offset…\tCtrl+D", [this] { moveBy(); }));
    needSelection(edit, edit->addAction("Deselect\tEsc", [this] { setSelection({}); }));
    needSelection(edit, edit->addAction("Copy\tCtrl+C", [this] { selectionOp(0); }));
    needSelection(edit, edit->addAction("Cut\tCtrl+X", [this] { selectionOp(1); }));
    auto paste = edit->addAction("Paste\tCtrl+V", [this] { chooseTool(Tool::Paste); });
    connect(edit, &QMenu::aboutToShow, this, [this, paste] { paste->setEnabled(!v->clipboard.empty()); });
    needSelection(edit, edit->addAction("Delete\tDel", [this] { selectionOp(2); }));
    auto placement = build->addMenu("Placement settings");
    auto setting = [this, placement](QString label, QString key, bool &value) {
        auto action = placement->addAction(label);
        if (!testing)
            value = QSettings().value(key, value).toBool();
        action->setCheckable(true);
        action->setChecked(value);
        connect(action, &QAction::toggled, this, [this, key, &value](bool on) {
            value = on;
            if (!testing)
                QSettings().setValue(key, on);
            v->refreshHover();
            v->update();
        });
    };
    setting("Orient single blocks to the clicked face", "placement/autoOrient", v->autoOrient);
    setting("Connect fences, panes and walls", "placement/connect", v->connectBlocks);
    setting("Place and erase door and bed pairs", "placement/pair", v->pairBlocks);
    build->addSeparator();
    needSelection(build, build->addAction("Fill selection\tG", [this] { selectionOp(3); }));
    needSelection(build, build->addAction("Shell selection", [this] { selectionOp(4); }));
    build->addAction("Replace material…\tCtrl+R", [this] { replace(); });
    build->addAction(icon("palette"), "Saved palettes…\tCtrl+Shift+P", [this] { showPalettes(*this); });
    needSelection(build, build->addAction("Material mix…", [this] { showMix(*this); }));
    build->addSeparator();
    build->addAction("Rotate 90°\tR", [this] { transform(Transform::Rotate); });
    build->addAction("Mirror X\tX", [this] { transform(Transform::MirrorX); });
    build->addAction("Mirror Z\tZ", [this] { transform(Transform::MirrorZ); });
    needSelection(build, build->addAction("Stack copies…", [this] { stack(); }));
    needSelection(build, build->addAction("Radial copies…", [this] { showRadial(*this); }));
    build->addSeparator();
    build->addAction("Adjust details in viewport\tJ", [this] { chooseTool(Tool::Detail); });
    build->addAction("Furnishings and lighting…", [this] { showDetailPanel(*this); });
    build->addAction("Style library and generators…", [this] { showStyle(*this); });
    build->addAction("Waterfront district…", [this] { showDistrict(*this); });
    needSelection(build, build->addAction("Sculpt terrain…", [this] { showTerrainTools(*this); }));
    needSelection(build, build->addAction("Resize architecture…", [this] { showArchitecture(*this); }));
    build->addAction("Profiles, paths and grading…", [this] { showModeling(*this); });
    plan->addAction("Strata Assist\tCtrl+K", [this] { assistPanel->open(); });
    plan->addAction("Local agent…", [this] { assistPanel->localAgent(); });
    plan->addAction(icon("layers"), "Parts and linked copies", [this] { showParts(); });
    needSelection(plan, plan->addAction("Save selection as part…\tCtrl+G", [this] { namePart(); }));
    plan->addSeparator();
    plan->addAction("Survey and site changes…", [this] { showSite(*this); });
    needSelection(plan, plan->addAction("Placement instructions…", [this] { placementInstructions(); }));
    plan->addAction(icon("list"), "Material list…\tCtrl+M", [this] { showMaterials(); });
    plan->addAction(icon("check"), "Check build…\tCtrl+Shift+M", [this] { showBuildChecks(*this); });
    plan->addSeparator();
    plan->addAction("Compare alternatives…", [this] { showAlternatives(*this); });
    plan->addAction("Review and revisions…", [this] { showRevisions(*this); });
    plan->addAction("Team review…", [this] { showTeam(*this); });
    plan->addSeparator();
    plan->addAction("Construction phases…", [this] { showPhases(*this); });
    plan->addAction(icon("grid"), "Layer guide…\tCtrl+L", [this] { showLayerPlan(*this); });
    plan->addAction("Construction progress…", [this] { showReconciliation(*this); });
    view->addAction("Frame build or selection\tF", [this] { v->fit(false); });
    view->addAction("Reset view\tHome", [this] { v->fit(); });
    freeCamAction = view->addAction("Free cam", [this](bool on) {
        v->setFreeCam(on);
        if (!testing)
            QSettings().setValue(cameraKey, on ? "free" : "perspective");
        v->setFocus();
    });
    freeCamAction->setCheckable(true);
    freeCamAction->setChecked(v->freeCam);
    freeCamAction->setShortcut(QKeySequence(Qt::Key_F5));
    freeCamAction->setAutoRepeat(false);
    addAction(freeCamAction);
    playAction = view->addAction(icon("play", accent), "Play in first person", [this] {
        if (play.active())
            play.leave();
        else
            play.enter();
    });
    playAction->setShortcut(QKeySequence(Qt::Key_F6));
    playAction->setAutoRepeat(false);
    addAction(playAction);
    sensitivityAction = view->addAction(icon("mouse"), "Camera settings…", this, &Editor::showSensitivity);
    sensitivityAction->setShortcut(QKeySequence(Qt::Key_F7));
    sensitivityAction->setAutoRepeat(false);
    addAction(sensitivityAction);
    auto gridAction = view->addAction("Grid", [this] { gridBtn->click(); });
    gridAction->setCheckable(true);
    view->addAction("Client preview…", [this] { v->clientPreview(); });
    auto shadowAction = view->addAction("Shadows", [this] { sunBtn->click(); });
    shadowAction->setCheckable(true);
    connect(view, &QMenu::aboutToShow, this, [this, gridAction, shadowAction] {
        gridAction->setChecked(v->grid);
        shadowAction->setChecked(v->shadows);
    });
    soundAction = view->addAction("Placement sounds\tM");
    soundAction->setCheckable(true);
    soundAction->setEnabled(audio.supported());
    if (audio.supported() && !testing && QSettings().value("sound", true).toBool())
        soundAction->setChecked(audio.enable(true));
    connect(soundAction, &QAction::triggered, this, [this](bool on) {
        if (!testing && !audio.enable(on)) {
            soundAction->setChecked(false);
            notify("Audio output unavailable");
            return;
        }
        if (!testing)
            QSettings().setValue("sound", on);
        notify(on ? "Placement sounds on" : "Placement sounds muted");
    });
    auto motion = view->addAction("Reduce motion");
    motion->setCheckable(true);
    motion->setObjectName("reduceMotion");
    v->reduceMotion = !testing && QSettings().value("reduceMotion", false).toBool();
    motion->setChecked(v->reduceMotion);
    connect(motion, &QAction::toggled, this, [this](bool reduced) {
        v->reduceMotion = reduced;
        if (!testing)
            QSettings().setValue("reduceMotion", reduced);
        v->confirmation.invalidate();
        v->fade.stop();
        if (reduced) {
            play.chips.clear();
            play.placed.clear();
            play.swing = play.sway = 0;
        }
        v->update();
    });
    view->addAction("Fullscreen\tF11", [this] { isFullScreen() ? showNormal() : showFullScreen(); });
    help->addAction("Builder tutorial", [this] { showTutorial(*this); })->setObjectName("builderTutorial");
    help->addAction("Controls and shortcuts\tF1", [this] { showGuide(); });
    help->addAction("About Strata", [this] {
        QMessageBox::about(this, "Strata",
                           "Strata 2.0 preview  ·  Minecraft build editor\nQt 6  ·  OpenGL 3.3\n" +
                               QString::number(assets.catalog.size()) + " blocks\n" +
                               (assets.jar ? "Local client " + assets.version
                                           : "No local client found. Using fallback models."));
    });
    r->addStretch();
    doc = button("", [this] { showProperties(); }, "box", "flat");
    doc->setToolTip("Edit project details");
    r->addWidget(doc);
    r->addStretch();
    auto playButton = button(" Play", [this] { playAction->trigger(); });
    playButton->setIcon(playAction->icon());
    playButton->setToolTip(
        "Build in first person  ·  F6\nEsc pauses. Press F6 again to return with your edits.");
    r->addWidget(playButton);
    r->addSpacing(10);
    undoBtn = action("undo", "Undo  ·  Ctrl+Z", [this] { undo(); });
    r->addWidget(undoBtn);
    redoBtn = action("redo", "Redo  ·  Ctrl+Shift+Z", [this] { undo(true); });
    r->addWidget(redoBtn);
    r->addSpacing(6);
    sep(r);
    r->addSpacing(9);
    auto saveBtn = button(" Save", [this] { save(); }, "save");
    saveBtn->setToolTip("Save project   ·   Ctrl+S");
    saveBtn->setFixedSize(87, 35);
    r->addWidget(saveBtn);
    r->addSpacing(4);
    auto ex = button(" Export", {}, "export", "export");
    r->addWidget(ex);
    ex->setFixedSize(106, 35);
    ex->setToolTip("Export the build, selection, image or plan");
    auto exports = new QMenu("Export", ex);
    addMenu(ex, exports);
    exports->addAction("Litematica  (.litematic)…", [this] { exportTo("litematic"); });
    exports->addAction("Axiom blueprint  (.bp)…", [this] { exportTo("bp"); });
    auto sub = exports->addMenu("Export selection");
    sub->addAction("Litematica…", [this] { exportTo("litematic", true); });
    sub->addAction("Axiom blueprint…", [this] { exportTo("bp", true); });
    exports->addSeparator();
    exports->addAction("Save to Litematica schematics…", [this] { exportTo("litematic", false, true); });
    exports->addAction("Save to Axiom blueprints…", [this] { exportTo("bp", false, true); });
    exports->addSeparator();
    auto changes = exports->addMenu("Export site changes");
    changes->addAction("Litematica…", [this] { exportTo("litematic", false, false, true); });
    changes->addAction("Axiom blueprint…", [this] { exportTo("bp", false, false, true); });
    connect(exports, &QMenu::aboutToShow, this, [this, sub, changes] {
        changes->setEnabled(bool(v->survey));
        sub->setEnabled(w.selection.has_value());
    });
    exports->addAction("Reviewed work packages…", [this] { showReconciliation(*this); });
    exports->addSeparator();
    exports->addAction("Viewport image  (.png)…", [this] { exportTo("png"); });
    exports->addAction("Layer guide  (.png)…", [this] { showLayerPlan(*this); });
    exports->addAction("Material list…", [this] { showMaterials(); });
    exports->addAction("Check build…", [this] { showBuildChecks(*this); });
}
void Editor::rail(QHBoxLayout *body) {
    auto rail = panel("rail");
    body->addWidget(rail);
    rail->setFixedWidth(72);
    auto l = makeLayout<QVBoxLayout>(rail, 2, 7);
    for (int i = 0; i < keys.size(); i++) {
        if (i == int(Tool::Paste))
            continue;
        if (i == 2 || i == 7) {
            l->addSpacing(3);
            sep(l);
            l->addSpacing(3);
        }
        auto t = action(
            keys[i], hints[i] + "  ·  " + letters[i], [this, i] { chooseTool(Tool(i)); }, "railtool", 21);
        t->setToolButtonStyle(Qt::ToolButtonTextUnderIcon);
        t->setText(toolNames[i]);
        t->setCheckable(true);
        t->setFixedWidth(58);
        t->setMinimumHeight(38);
        t->setMaximumHeight(55);
        l->addWidget(t, 1);
        t->setProperty("tool", i);
        tools << t;
    }
    l->addStretch();
    l->addWidget(action("help", "Controls  ·  F1", [this] { showGuide(); }), 0, Qt::AlignCenter);
}
void Editor::bottom(QVBoxLayout *main) {
    auto bar = panel("bottom");
    bar->setFixedHeight(33);
    main->addWidget(bar);
    auto l = makeLayout<QHBoxLayout>(bar, 10);
    l->setContentsMargins(16, 6, 16, 6);
    l->addWidget(glyph("box", 15, accent));
    l->addWidget(count = label("", "tiny"));
    sep(l);
    l->addWidget(glyph("ruler", 15));
    l->addWidget(extent = label("", "tiny"));
    sep(l);
    l->addWidget(glyph("axis", 15));
    l->addWidget(position = label("X   —      Y   —      Z   —", "tiny"));
    l->addWidget(info = label("", "tiny"));
    info->setTextFormat(Qt::PlainText);
    info->setSizePolicy(QSizePolicy::Preferred, QSizePolicy::Preferred);
    info->setMinimumWidth(0);
    position->setToolTip("Coordinates of the current tool target");
    extent->setToolTip("Build dimensions in blocks   ·   X × Y × Z");
    l->addStretch();
    l->addWidget(glyph("mouse", 15));
    navigation = label("Right drag   Orbit       Middle drag   Pan       Scroll   Zoom", "tiny");
    l->addWidget(navigation);
    v->freeCamChanged = [this] {
        freeCamAction->setChecked(v->freeCam);
        v->hoverChanged();
        v->planeChanged();
        options();
    };
}
void Editor::sidebar(QHBoxLayout *body) {
    auto side = panel("side");
    side->setFixedWidth(318);
    body->addWidget(side);
    auto sidebarLayout = makeLayout<QVBoxLayout>(side);
    auto head = row(sidebarLayout, 2);
    head->setContentsMargins(9, 13, 9, 6);
    blocksTab = button(" Blocks", [this] { showParts(false); }, "library", "flat");
    partsTab = button(" Parts", [this] { showParts(); }, "layers", "flat");
    assistTab = button(" Assist", [this] { assistPanel->open(); }, "assist", "flat");
    assistTab->setToolTip("Strata Assist  ·  Ctrl+K");
    for (auto tab : {blocksTab, partsTab, assistTab}) {
        tab->setObjectName("sidebarTab");
        tab->setCheckable(true);
        head->addWidget(tab, 1);
    }
    blocksTab->setChecked(true);
    head->addWidget(action("list", "Material list  ·  Ctrl+M", [this] { showMaterials(); }));
    head->addWidget(action("check", "Check build  ·  Ctrl+Shift+M", [this] { showBuildChecks(*this); }));
    sidebarPages = new QStackedWidget;
    sidebarLayout->addWidget(sidebarPages, 1);
    auto blocks = new QWidget;
    sidebarPages->addWidget(blocks);
    partsPanel = new PartsPanel(*this);
    sidebarPages->addWidget(partsPanel);
    assistPanel = new AssistPanel(*this);
    sidebarPages->addWidget(assistPanel);
    auto l = makeLayout<QVBoxLayout>(blocks);
    auto top = makeLayout<QVBoxLayout>(nullptr, 10);
    top->setContentsMargins(16, 6, 16, 6);
    l->addLayout(top);
    search = new QLineEdit;
    search->setPlaceholderText("Search blocks   ( / )");
    search->setToolTip("Press / to search. Press Down to browse results or Enter to equip the first block.");
    search->setAccessibleName("Search blocks");
    search->setClearButtonEnabled(true);
    search->setFixedHeight(36);
    search->addAction(icon("search", muted), QLineEdit::LeadingPosition);
    top->addWidget(search);
    auto tools = row(top);
    category = button(categoryName);
    tools->addWidget(category, 1);
    tools->addWidget(blockCount = label("", "tiny"));
    category->setStyleSheet("text-align:left;padding-left:10px;");
    auto indicator = new QHBoxLayout(category);
    indicator->setContentsMargins(0, 0, 9, 0);
    indicator->addStretch();
    auto chevron = glyph("down", 15);
    chevron->setAttribute(Qt::WA_TransparentForMouseEvents);
    indicator->addWidget(chevron);
    auto cats = new QMenu("Categories", category);
    addMenu(category, cats);
    auto group = new QActionGroup(cats);
    cats->setMinimumWidth(222);
    for (QString s : {"All blocks", "In this build", "Wood", "Stone", "Nature", "Colors", "Glass", "Lighting",
                      "Redstone", "Metal", "Decoration"}) {
        auto item = cats->addAction(s, [this, s] {
            categoryName = s;
            category->setText(s);
            filter();
        });
        group->addAction(item);
        item->setCheckable(true);
        item->setChecked(categoryName == s);
    }
    favBtn = action(
        "star", "Show favorites  ·  Right-click a block to favorite it", [this] { filter(); }, "button");
    favBtn->setCheckable(true);
    tools->addWidget(favBtn);
    tools->addWidget(action(
        "palette", "Saved hotbar palettes  ·  Ctrl+Shift+P", [this] { showPalettes(*this); }, "button"));
    library = new Tiles(assets, false);
    library->favorites = &favs;
    library->returnToSearch = [this] { search->setFocus(Qt::TabFocusReason); };
    auto wrapper = row(l, 0);
    wrapper->addSpacing(13);
    wrapper->addWidget(library);
    wrapper->addSpacing(6);
    l->setStretchFactor(wrapper, 1);
    library->choose = [this](int i, bool right) {
        auto id = library->items[i];
        if (right)
            favorite(id);
        else {
            use(categoryName == "In this build" || favBtn->isChecked() ? id : placementDefault(id));
            if (v->tool == Tool::Pick || v->tool == Tool::Hand || v->tool == Tool::Erase)
                chooseTool(Tool::Build);
            v->setFocus();
        }
    };
    connect(search, &QLineEdit::textChanged, this, [this] { filter(); });
    connect(search, &QLineEdit::returnPressed, this, [this] {
        if (!library->items.empty())
            library->choose(0, false);
    });
    sep(l);
    auto active = row(l, 10);
    active->setContentsMargins(17, 11, 16, 11);
    active->addWidget(activeIcon = label(""));
    activeIcon->setFixedSize(44, 44);
    auto blockInfo = makeLayout<QVBoxLayout>(nullptr, 2);
    blockInfo->addWidget(activeName = label("", "heading"));
    blockInfo->addWidget(activeState = label("", "tiny"));
    active->addLayout(blockInfo, 1);
    active->addWidget(action("settings", "Block state…", [this] { showStates(); }, "button"));
    sep(l);
    controls = makeLayout<QVBoxLayout>(nullptr, 10);
    controls->setContentsMargins(17, 15, 17, 17);
    l->addLayout(controls);
    QSettings settings;
    for (auto name : testing ? QStringList{} : settings.value("favorites").toStringList())
        favs << block(name);
}
void Editor::filter(bool keepScroll) {
    static const QHash<QString, QString> patterns = {
        {"Wood", "oak|birch|spruce|bamboo|mangrove|acacia|warped|crimson|jungle|cherry|planks|wood"},
        {"Stone",
         "stone|deepslate|granite|diorite|andesite|brick|tuff|basalt|slate|quartz|calcite|prismarine"},
        {"Nature", "leaves|grass|sapling|flower|sapling|dirt|moss|sand|azalea|bush|fern|lily|poppy|fungus|"
                   "daisy|tulip|vine|coral|snow|water|ice|gravel|mud|root|kelp|mushroom|orchid|cactus|bloom"},
        {"Colors", "wool|concrete|terracotta|carpet|glazed|powder"},
        {"Glass", "glass|pane"},
        {"Lighting", "lamp|lantern|torch|light|glow|candle|campfire|magma|end_rod"},
        {"Redstone", "redstone|piston|lever|button|repeater|comparator|target|observer|dispenser|hopper|rail|"
                     "plate|daylight|dropper|tripwire|sculk|tnt|note_block"},
        {"Metal", "iron|copper|gold|netherite|chain|anvil"},
        {"Decoration", "pot|banner|bed|skull|head|shelf|frame|sign|bookshelf|carpet|fence|gate|trapdoor|door|"
                       "lantern|coral"}};
    auto &items = library->items;
    bool favorites = favBtn->isChecked();
    items = favorites ? favs : assets.catalog;
    if (categoryName == "In this build") {
        if (libraryRevision != w.revision) {
            QSet<Id> used;
            w.visit(w.bounds(), [&](Pos, Id id) { used.insert(id); });
            buildMaterials = used.values();
            std::sort(buildMaterials.begin(), buildMaterials.end(),
                      [](Id a, Id b) { return nameOf(a) < nameOf(b); });
            libraryRevision = w.revision;
        }
        if (!favorites)
            items = buildMaterials;
        else
            items.removeIf([&](Id id) { return !buildMaterials.contains(id); });
    } else if (patterns.contains(categoryName)) {
        QRegularExpression re(patterns.value(categoryName));
        items.removeIf([&](Id id) { return !display(id).contains(re); });
    }
    library->match(search->text());
    library->emptyHint = favorites && favs.isEmpty()
                             ? "No favorites yet. Right-click a block in the library or hotbar to add one."
                         : categoryName == "In this build" && buildMaterials.isEmpty()
                             ? "No blocks in this build yet. Choose All blocks to get started."
                         : favorites ? "No matching favorites. Clear the star filter to see more blocks."
                         : categoryName != "All blocks" ? "No matches in this category. Try All blocks."
                                                        : "No results. Try a shorter name or block ID.";
    blockCount->setText(number(items.size()));
    library->current = library->itemFor(v->selected, favorites || categoryName == "In this build");
    if (!keepScroll)
        library->verticalScrollBar()->setValue(0);
    library->refresh();
}
void Editor::overlays() {
    floatBox = panel("float");
    floatBox->setParent(v);
    auto l = makeLayout<QHBoxLayout>(floatBox, 2, 4);
    cameraButton = button("Perspective", {}, "box", "flat");
    cameraButton->setStyleSheet("QPushButton{padding:5px 20px 5px 5px;}");
    cameraButton->setAccessibleName("Camera view");
    auto camMenu = new QMenu("Camera", cameraButton);
    addMenu(cameraButton, camMenu);
    auto mode = [this](bool ortho) {
        v->setFreeCam(false);
        v->ortho = ortho;
        if (!testing)
            QSettings().setValue(cameraKey, ortho ? "orthographic" : "perspective");
        v->planeChanged();
        v->refreshHover();
        v->update();
    };
    auto perspective = camMenu->addAction("Perspective", [=] { mode(false); });
    auto ortho = camMenu->addAction("Orthographic", [=] { mode(true); });
    perspective->setCheckable(true);
    ortho->setCheckable(true);
    connect(camMenu, &QMenu::aboutToShow, this, [this, perspective, ortho] {
        perspective->setChecked(!v->freeCam && !v->ortho);
        ortho->setChecked(v->ortho);
    });
    camMenu->addAction(freeCamAction);
    camMenu->addAction(playAction);
    camMenu->addAction(sensitivityAction);
    camMenu->addSeparator();
    camMenu->addAction("Isometric", [this, mode] {
        mode(true);
        v->setPlane(1);
        v->angle(.7854, .61548);
    });
    auto elevation = [&](QString name, int axis, Qt::Key key) {
        auto action = camMenu->addAction(name, [this, axis] {
            v->setPlane(axis, true);
            v->setFocus();
        });
        action->setShortcut(QKeySequence(key));
        addAction(action);
    };
    elevation("Top", 1, Qt::Key_F2);
    elevation("Front", 2, Qt::Key_F3);
    elevation("Right", 0, Qt::Key_F4);
    camMenu->addAction("Reset view", [this] {
        v->setPlane(1);
        v->fit();
    });
    l->addWidget(cameraButton);
    auto down = glyph("down", 13);
    down->setAttribute(Qt::WA_TransparentForMouseEvents);
    auto cameraIcon = new QHBoxLayout(cameraButton);
    cameraIcon->setContentsMargins(0, 0, 4, 0);
    cameraIcon->addStretch();
    cameraIcon->addWidget(down);
    auto speed = button(
        {},
        [this] {
            showSensitivity();
            v->setFocus();
        },
        "speed", "flat");
    speed->setAccessibleName("Free cam speed");
    speed->setToolTip("Free cam speed in blocks per second  ·  Ctrl + scroll\nCamera settings  ·  F7");
    speed->setStyleSheet("padding:5px;");
    l->addWidget(speed);
    v->speedChanged = [this] {
        if (!testing)
            QSettings().setValue(speedKey, v->flightSpeed);
        if (!play.active())
            v->planeChanged();
    };
    l->addSpacing(4);
    sep(l);
    l->addWidget(gridBtn = action(
                     "grid", "Toggle grid",
                     [this] {
                         v->grid = gridBtn->isChecked();
                         v->update();
                     },
                     "toggle", 17));
    gridBtn->setCheckable(true);
    gridBtn->setChecked(true);
    l->addWidget(sunBtn = action(
                     "sun", "Toggle shadows",
                     [this] {
                         v->shadows = sunBtn->isChecked();
                         v->update();
                     },
                     "toggle", 17));
    sunBtn->setCheckable(true);
    sunBtn->setChecked(true);
    l->addWidget(action("focus", "Frame build or selection  ·  F", [this] { v->fit(false); }, "plain", 17));
    sep(l);
    l->addSpacing(3);
    auto planes = button("XZ", {}, "down", "flat");
    planes->setStyleSheet("padding:5px;");
    auto planeMenu = new QMenu("Workplane", planes);
    addMenu(planes, planeMenu);
    auto choosePlane = [&](QString name, int axis) {
        auto item = planeMenu->addAction(name, [this, axis] {
            v->setPlane(axis);
            v->setFocus();
        });
        item->setCheckable(true);
        connect(planeMenu, &QMenu::aboutToShow, this,
                [this, item, axis] { item->setChecked(v->planeAxis == axis); });
    };
    choosePlane("XZ   ·   Set Y elevation", 1);
    choosePlane("XY   ·   Set Z depth", 2);
    choosePlane("YZ   ·   Set X depth", 0);
    planeMenu->addSeparator();
    planeMenu->addAction("Set Clip Y…", [this] {
        bool ok = false;
        auto y = QInputDialog::getInt(this, "Clip Y", "Hide blocks above Y", v->planeOrigin.y, -30000000,
                                      30000000, 1, &ok);
        if (ok)
            v->layer(y, true);
        v->setFocus();
    });
    planes->setToolTip("Change the drawing plane without rotating the camera. Use F2, F3 or F4 to align.");
    l->addWidget(planes);
    layer = spin(-30000000, 30000000, 0, [this](int n) { v->setDepth(n); });
    layer->setAccessibleName("Workplane coordinate");
    layer->setToolTip("Workplane coordinate  ·  [ and ]   ·   Hold Ctrl to target the grid");
    l->addWidget(layer);
    cut = button("Clip Y", [this] { v->layer(v->planeOrigin.y, cut->isChecked()); }, {}, "flat");
    cut->setCheckable(true);
    cut->setStyleSheet("padding:5px;");
    l->addWidget(cut);
    v->planeChanged = [this, planes, speed] {
        const QSignalBlocker preventFeedback(layer);
        int axis = v->planeAxis;
        planes->setText(axis == 1 ? "XZ" : axis == 2 ? "XY" : "YZ");
        auto prefix = QString("XYZ").mid(axis, 1) + " ";
        if (layer->prefix() != prefix)
            layer->setPrefix(prefix);
        if (layer->value() != v->depth())
            layer->setValue(v->depth());
        layer->setFixedWidth(std::max(72, layer->fontMetrics().horizontalAdvance(layer->text()) + 32));
        cut->setChecked(v->cut);
        cut->setText(v->cut && axis != 1 ? QString("Y ≤ %1").arg(v->planeOrigin.y) : "Clip Y");
        cut->setToolTip(QString("Hide blocks above Y %1  ·  Y\n"
                                "Brushes, shapes and connected fill skip hidden blocks.\n"
                                "Pastes must fit below the cut. Selection commands use their full bounds.\n"
                                "Change the height in the workplane menu.")
                            .arg(v->planeOrigin.y));
        auto projection = v->freeCam ? "Free cam" : v->ortho ? "Orthographic" : "Perspective";
        cameraButton->setToolTip(v->freeCam
                                     ? "Free cam  ·  F5\nWASD to fly. Space to rise. Shift to descend.\n"
                                       "Ctrl + arrows to look. Alt + arrows to move a selection.\n"
                                       "Ctrl + scroll changes speed. F7 opens camera settings."
                                     : QString("Camera view  ·  %1").arg(projection));
        cameraButton->setText(projection);
        speed->setText(QString("%1 blocks/s").arg(v->flightSpeed));
        speed->setVisible(v->freeCam);
        // Keep long coordinates from covering the axis gizmo at the minimum window width.
        int room = std::max(454, v->width() - 150);
        if (floatBox->sizeHint().width() > room)
            speed->setText(QString::number(v->flightSpeed));
        if (floatBox->sizeHint().width() > room)
            cameraButton->setText({});
        if (floatBox->sizeHint().width() > room)
            speed->hide();
        floatBox->adjustSize();
    };
    v->planeChanged();
    floatBox->move(18, 18);
    hotbar = new Tiles(assets, true);
    hotbar->favorites = &favs;
    library->inspected = hotbar->inspected = [this](Id id) {
        if (!id) {
            if (v->hoverChanged)
                v->hoverChanged();
            return;
        }
        auto name = pretty(id);
        navigation->setText(library->hasFocus() || hotbar->hasFocus()
                                ? "Enter   Equip      F   Favorite      Esc   Canvas"
                                : "Click   Equip      Right-click   Favorite");
        int room = centralWidget()->width() - 181 - position->sizeHint().width() -
                   navigation->sizeHint().width() - count->sizeHint().width() - extent->sizeHint().width();
        info->setText(info->fontMetrics().elidedText(name, Qt::ElideRight, std::max(0, room)));
        info->setToolTip(nameOf(id));
    };
    hotbar->setParent(v);
    auto savedBar = testing ? QStringList{} : QSettings().value("hotbar").toStringList();
    if (savedBar.size() != 9)
        savedBar =
            QString("grass_block stone_bricks spruce_planks oak_log oak_leaves[persistent=true] glass bricks "
                    "oxidized_copper lantern")
                .split(' ');
    for (auto s : savedBar)
        hotbar->items << block(s);
    hotbar->choose = [this](int i, bool right) {
        if (right) {
            favorite(hotbar->items[i]);
            return;
        }
        slot = i;
        use(hotbar->items[i]);
        v->setFocus();
        if (v->tool == Tool::Erase || v->tool == Tool::Hand || v->tool == Tool::Pick)
            chooseTool(Tool::Build);
    };
    toast = label("", "toast");
    toast->setParent(v);
    toast->setTextFormat(Qt::PlainText);
    toast->setAlignment(Qt::AlignCenter);
    toast->setAttribute(Qt::WA_TransparentForMouseEvents);
    toast->hide();
}
void Editor::arrange() {
    if (!hotbar || !v)
        return;
    if (auto brand = centralWidget()->findChild<QLabel *>("wordmark"))
        brand->setVisible(centralWidget()->width() >= 1090);
    documentCaption(*this);
    int iconSize = height() < 730 ? 16 : height() < 820 ? 18 : 21;
    for (auto tool : tools)
        if (tool->iconSize().width() != iconSize)
            tool->setIconSize({iconSize, iconSize});
    int side = std::clamp(std::min(v->width() / 11, v->height() / 12), 42, 66);
    hotbar->setGeometry((v->width() - side * 9) / 2, v->height() - side - 22, side * 9, side);
    if (!play.active())
        v->planeChanged();
    int available = std::clamp(v->width() - 48, 120, 680);
    toast->setMaximumWidth(available);
    toast->setWordWrap(toast->fontMetrics().horizontalAdvance(toast->text()) + 38 > available);
    toast->adjustSize();
    toast->move((v->width() - toast->width()) / 2, hotbar->y() - toast->height() - 13);
}
void Editor::favorite(Id id) {
    if (favs.removeAll(id))
        notify("Removed from favorites");
    else {
        favs << id;
        notify(pretty(id) + " added to favorites");
    }
    QStringList list;
    for (auto item : favs)
        list << nameOf(item);
    if (!testing)
        QSettings().setValue("favorites", list);
    hotbar->viewport()->update();
    if (favBtn->isChecked())
        filter(true);
    else
        library->viewport()->update();
}
void Editor::use(Id id, bool setSlot) {
    if (!id)
        return;
    v->confirmedAt = {-1, -1};
    v->selected = id;
    activeIcon->setPixmap(assets.icon(id).scaled(43, 43, Qt::IgnoreAspectRatio, Qt::SmoothTransformation));
    activeName->setText(activeName->fontMetrics().elidedText(pretty(id), Qt::ElideRight, 178));
    activeState->setText(activeState->fontMetrics().elidedText(nameOf(id), Qt::ElideRight, 180));
    activeName->setToolTip(nameOf(id));
    activeState->setToolTip(nameOf(id));
    library->current = library->itemFor(id, favBtn->isChecked() || categoryName == "In this build");
    library->viewport()->update();
    if (setSlot) {
        hotbar->items[slot] = id;
        hotbar->current = slot;
        hotbar->viewport()->update();
        QStringList list;
        for (auto item : hotbar->items)
            list << nameOf(item);
        if (!testing)
            QSettings().setValue("hotbar", list);
    }
    if (play.active()) {
        play.restingHit.reset();
        play.plan();
    } else
        v->refreshHover();
    v->update();
}
void Editor::chooseTool(Tool t) {
    if (t == Tool::Paste && v->clipboard.empty()) {
        notify("Copy a selection first");
        return;
    }
    v->setTool(t);
    v->hoverChanged();
    options();
    v->setFocus();
}
void Editor::options() {
    clearLayout(controls);
    auto tool = v->tool;
    for (auto button : tools)
        button->setChecked(button->property("tool").toInt() == int(tool));
    auto header = row(controls);
    header->addWidget(glyph(keys[int(tool)], 17, accent));
    header->addWidget(label(toolNames[int(tool)] + " tool", "heading"));
    header->addStretch();
    header->addWidget(label(QString(letters[int(tool)]), "tiny"));
    auto check = [&](QString text, bool &flag) {
        auto b = new QCheckBox(text);
        b->setFocusPolicy(Qt::TabFocus);
        b->setChecked(flag);
        connect(b, &QCheckBox::toggled, this, [this, &flag](bool on) {
            flag = on;
            v->refreshHover();
            v->update();
        });
        return b;
    };
    if (tool == Tool::Detail) {
        auto hint = label(QString("Click a block or object to edit it. Drag furniture to move. "
                                  "Hold %1 while dragging to change height.")
                              .arg(v->freeCam ? "Q" : "Shift"),
                          "muted");
        hint->setWordWrap(true);
        controls->addWidget(hint);
        controls->addWidget(button("Furnishings and lighting…", [this] { showDetailPanel(*this); }));
        controls->addWidget(check("Show detail labels", v->detailLabels));
        return;
    }
    if (tool == Tool::Select) {
        if (!w.selection) {
            auto hint = label(
                "Click two opposite corners in the viewport. Press N to enter exact coordinates.", "muted");
            hint->setWordWrap(true);
            controls->addWidget(hint);
            controls->addWidget(button("Set selection bounds…", [this] { showSelection(); }, "edit"));
            return;
        }
        auto bounds = button(
            w.selection ? dims(w.selection->size()) + "   ·   Bounds" : "Set selection bounds…",
            [this] { showSelection(); }, "edit");
        controls->addWidget(bounds);
        auto a = row(controls);
        a->addWidget(button("Copy", [this] { selectionOp(0); }));
        a->addWidget(button("Fill", [this] { selectionOp(3); }));
        a->addWidget(button("Delete", [this] { selectionOp(2); }));
        auto b = row(controls);
        b->addWidget(button("Rotate", [this] { transform(Transform::Rotate); }));
        b->addWidget(button("Flip X", [this] { transform(Transform::MirrorX); }));
        b->addWidget(button("Stack…", [this] { stack(); }));
        controls->addWidget(label(v->freeCam ? "Move with Alt + arrows or Alt + PgUp / PgDn"
                                             : "Move with arrows and Page Up / Down",
                                  "tiny"));
        auto more = row(controls);
        more->addWidget(button("Move by…", [this] { moveBy(); }));
        more->addWidget(button("Save part…", [this] { namePart(); }, "layers"));
        return;
    }
    if (tool == Tool::Paste) {
        controls->addWidget(label(dims(v->clipboard.size) + "    ·    Click to stamp", "muted"));
        controls->addWidget(button("Place by coordinates…", [this] { pasteAt(); }));
        controls->addWidget(check("Clear all gaps", v->includeAir));
        if (!v->clipboard.intent.empty())
            controls->addWidget(label("Explicit clear cells always apply", "tiny"));
        if (!v->clipboard.parts.isEmpty())
            controls->addWidget(check("Keep parts and links", v->includeParts));
        auto r = row(controls);
        r->addWidget(button("Rotate", [this] { transform(Transform::Rotate); }));
        r->addWidget(button("Flip X", [this] { transform(Transform::MirrorX); }));
        r->addWidget(button("Flip Z", [this] { transform(Transform::MirrorZ); }));
        return;
    }
    if (tool == Tool::Hand || tool == Tool::Fill || tool == Tool::Pick) {
        auto txt = label(
            tool == Tool::Hand && v->freeCam ? "Left drag to orbit. Right drag to look around. Middle drag "
                                               "to pan. Use the arrows or WASD to fly."
            : tool == Tool::Hand
                ? "Left drag to orbit. Middle drag to pan. Hold right mouse and use WASD, Q and E to fly. "
                  "Press F5 for free cam."
            : tool == Tool::Pick
                ? "Click a block to use its material and state. Alt-click samples from any drawing tool."
                : "Click a block to replace its connected neighbors of the same state. A selection limits "
                  "the fill.",
            "muted");
        txt->setWordWrap(true);
        controls->addWidget(txt);
        return;
    }
    if (tool == Tool::Build || tool == Tool::Erase || tool == Tool::Paint) {
        if (tool == Tool::Paint)
            controls->addWidget(check("Preserve compatible states", v->preservePaint));
        auto size = row(controls);
        size->addWidget(label("Brush size", "muted"));
        auto slider = new QSlider(Qt::Horizontal);
        slider->setRange(0, 24);
        slider->setAccessibleName("Brush radius");
        slider->setFocusPolicy(Qt::TabFocus);
        slider->setToolTip("Odd diameters keep the brush centered on one block");
        slider->setValue(v->radius);
        size->addWidget(slider, 1);
        auto value = spin(1, 49, v->radius * 2 + 1);
        value->setAccessibleName("Brush size in blocks");
        value->setToolTip(slider->toolTip());
        value->setSingleStep(2);
        value->setFixedWidth(53);
        size->addWidget(value);
        connect(slider, &QSlider::valueChanged, value, [this, value](int n) {
            v->radius = n;
            v->refreshHover();
            value->setValue(n * 2 + 1);
            v->update();
        });
        connect(value, &QSpinBox::valueChanged, slider, [slider, value](int n) {
            slider->setValue((n - 1) / 2);
            value->setValue(slider->value() * 2 + 1);
        });
        auto shape = row(controls);
        shape->addWidget(label("Shape", "muted"));
        shape->addStretch();
        for (bool round : {false, true}) {
            auto b = button(
                round ? " Round" : " Cube",
                [this, round] {
                    v->roundBrush = round;
                    options();
                },
                round ? "sphere" : "box");
            b->setCheckable(true);
            b->setChecked(v->roundBrush == round);
            shape->addWidget(b);
        }
    } else {
        controls->addWidget(label("Click two opposite corners", "muted"));
        if (tool != Tool::Line) {
            auto l = row(controls);
            l->addWidget(label("Height / depth", "muted"));
            auto h = spin(1, 8192, v->heightBlocks, [this](int n) {
                v->heightBlocks = n;
                v->update();
            });
            l->addWidget(h);
            l->addStretch();
            l->addWidget(check("Hollow", v->hollow));
            h->setToolTip("Extends along the workplane normal when both corners share its coordinate");
        }
    }
    auto mirror = row(controls);
    mirror->addWidget(label("Mirror", "muted"));
    mirror->addStretch();
    auto addMirror = [&](QString axis, int twice, bool &on) {
        auto coord = QString::number(twice * .5, 'f', twice % 2 ? 1 : 0);
        auto box = check(coord.size() <= 6 ? axis + " " + coord : axis, on);
        box->setToolTip("Mirror around " + axis + " = " + coord + ". Use half steps between blocks.");
        mirror->addWidget(box);
    };
    addMirror("X", v->mirrorTwice.x, v->mirrorX);
    addMirror("Z", v->mirrorTwice.z, v->mirrorZ);
    mirror->addWidget(action("axis", "Set mirror planes…", [this] {
        QDialog dlg(this);
        dlg.setWindowTitle("Mirror planes");
        auto l = makeLayout<QVBoxLayout>(&dlg, 12, 16);
        l->addWidget(label("Use whole blocks for odd widths and half steps for even widths."));
        l->addWidget(label("0 passes through block 0.  0.5 falls between blocks 0 and 1.", "tiny"));
        auto field = [&](QString axis, int twice, bool enabled) {
            auto r = row(l);
            auto on = new QCheckBox("Mirror " + axis);
            on->setChecked(enabled);
            r->addWidget(on);
            auto pos = new QDoubleSpinBox;
            pos->setLocale(QLocale::c());
            pos->setDecimals(1);
            pos->setSingleStep(.5);
            pos->setRange(-30000000, 30000000);
            pos->setValue(twice * .5);
            pos->setKeyboardTracking(false);
            connect(pos, &QDoubleSpinBox::valueChanged, pos,
                    [pos](double n) { pos->setValue(std::round(n * 2) * .5); });
            r->addWidget(pos, 1);
            return std::pair{on, pos};
        };
        auto x = field("X", v->mirrorTwice.x, v->mirrorX);
        auto z = field("Z", v->mirrorTwice.z, v->mirrorZ);
        auto bounds = w.selection.value_or(w.bounds());
        if (bounds.valid())
            l->addWidget(button(w.selection ? "Center on selection" : "Center on build", [=] {
                x.second->setValue((bounds.lo.x + bounds.hi.x) * .5);
                z.second->setValue((bounds.lo.z + bounds.hi.z) * .5);
            }));
        dialogBtns(dlg, l);
        if (dlg.exec()) {
            v->mirrorTwice = {qRound(x.second->value() * 2), 0, qRound(z.second->value() * 2)};
            v->mirrorX = x.first->isChecked();
            v->mirrorZ = z.first->isChecked();
            options();
            v->update();
        }
        v->setFocus();
    }));
}
void Editor::undo(bool redo) {
    auto &stack = redo ? w.future : w.history;
    if (stack.empty()) {
        notify(redo ? "Nothing to redo" : "Nothing to undo");
        return;
    }
    auto name = stack.back().name;
    v->cancel();
    w.undo(redo);
    updateUi(true);
    notify((redo ? "Redid   ·   " : "Undid   ·   ") + name);
}
void Editor::updateUi(bool refreshTool) {
    if (v->routeRevision != w.revision) {
        v->clearRoute();
        v->routeRevision = w.revision;
    }
    v->syncSurvey();
    auto title = w.title + (modified() ? "  •" : "");
    setWindowTitle(title + " — Strata");
    documentCaption(*this);
    undoBtn->setEnabled(!w.history.empty());
    redoBtn->setEnabled(!w.future.empty());
    undoBtn->setToolTip(w.history.empty() ? "Nothing to undo"
                                          : "Undo " + w.history.back().name + "   ·   Ctrl+Z");
    redoBtn->setToolTip(w.future.empty() ? "Nothing to redo"
                                         : "Redo " + w.future.back().name + "   ·   Ctrl+Shift+Z");
    count->setText(w.count == 1 ? "1 block" : number(w.count) + " blocks");
    extent->setText(dims(w.bounds().size()));
    partsPanel->refresh();
    assistPanel->refresh();
    if (categoryName == "In this build")
        filter(true);
    if (refreshTool && v->tool == Tool::Select)
        options();
    v->refreshHover();
    v->update();
}
void Editor::notify(QString s) {
    toast->setText(s);
    toast->show();
    arrange();
    toastTimer.start(std::clamp(int(1400 + s.size() * 32), 2100, 7500));
}
void Editor::finishEdit() {
    if (!w.active)
        return;
    if (!w.active->allowDetailChange) {
        auto loss = detailLoss(w, w.active->transferred);
        if (loss.count()) {
            QMessageBox box(
                QMessageBox::Warning, "Protect details",
                QString("This edit would discard or strand %1 detailed blocks or objects.").arg(loss.count()),
                QMessageBox::Cancel, this);
            box.setObjectName("detailLossDialog");
            box.setTextFormat(Qt::PlainText);
            box.setInformativeText(loss.reason);
            QStringList points;
            for (auto p : loss.cells.mid(0, 100))
                points << coords(p);
            if (!points.empty())
                box.setDetailedText(points.join("\n"));
            auto skip =
                w.active->transferred
                    ? nullptr
                    : box.addButton(loss.removed.empty() ? "Skip affected"
                                                         : "Keep original objects and affected blocks",
                                    QMessageBox::ActionRole);
            auto remove = box.addButton("Remove details", QMessageBox::DestructiveRole);
            box.setDefaultButton(QMessageBox::Cancel);
            box.exec();
            if (skip && box.clickedButton() == skip)
                skipDetailLoss(w, loss);
            else if (box.clickedButton() != remove) {
                w.cancel();
                return;
            }
        }
    }
    v->reconcileConnections();
    if (reviewSiteEdit(*this) && confirmHidden(*this))
        w.commit();
    else
        w.cancel();
}

void Editor::placementInstructions() {
    if (!w.selection) {
        notify("Select a region to control its empty cells");
        return;
    }
    auto b = *w.selection;
    qint64 placed = 0;
    w.visit(b, [&](Pos, Id) { ++placed; });
    qint64 clear = 0;
    try {
        clear = clearCount(w, b);
    } catch (const std::exception &ex) {
        warning(this, ex.what());
        return;
    }
    auto remaining = b.volume() - placed - clear;
    QMessageBox box(QMessageBox::Question, "Placement instructions",
                    QString("%1 placed   ·   %2 cleared   ·   %3 untouched")
                        .arg(number(placed), number(clear), QLocale().toString(remaining, 'f', 0)),
                    QMessageBox::Cancel, this);
    box.setObjectName("intentDialog");
    box.setInformativeText("Choose what happens to existing site blocks in the empty cells of this "
                           "selection. Placed blocks always take priority.");
    auto excavate = box.addButton("Clear gaps", QMessageBox::ActionRole);
    auto skip = box.addButton("Leave gaps untouched", QMessageBox::ActionRole);
    box.setDefaultButton(QMessageBox::Cancel);
    box.exec();
    if (box.clickedButton() != excavate && box.clickedButton() != skip)
        return;
    apply("Placement instructions", [&] { w.intent.mark(b, box.clickedButton() == excavate); });
}

void Editor::apply(QString label, std::function<void()> fn) {
    v->cancel();
    try {
        w.begin(label);
        fn();
        finishEdit();
    } catch (const std::exception &e) {
        w.cancel();
        warning(this, e.what());
    }
    updateUi(true);
}
void Editor::setSelection(std::optional<Box> b) {
    w.selection = b && b->valid() ? b : std::nullopt;
    if (w.selection)
        chooseTool(Tool::Select);
    updateUi(true);
}
void Editor::selectionOp(int op) {
    if (!w.selection) {
        notify("Select a region first  ·  V");
        return;
    }
    auto b = *w.selection;
    Pattern pendingCut;
    if (op < 2) {
        if (b.volume() > 32000000 && w.count > 8000000) {
            notify("Copy a smaller region");
            return;
        }
        try {
            if (!op) {
                v->clipboard.copy(w, b, true);
                v->includeAir = false;
                v->includeParts = true;
                notify(number(v->clipboard.blocks.size()) + " blocks copied");
                return;
            }
            pendingCut.copy(w, b, true);
            if (pendingCut.empty()) {
                notify("Nothing to cut");
                return;
            }
            for (const auto &[q, t] : pendingCut.tiles)
                checkTileMove(t);
            World test;
            stampEntities(test, pendingCut.entities, b.lo, false);
        } catch (const std::exception &e) {
            warning(this, e.what());
            return;
        }
    }
    const auto revision = w.revision;
    apply(op == 1   ? "Cut"
          : op == 2 ? "Delete"
                    : "Fill",
          [&, b] {
              if (op == 1 || op == 2)
                  removeEntities(w, b);
              if (op == 1) {
                  w.active->transferred = b;
                  w.intent.mark(b, false);
                  for (const auto &part : pendingCut.parts)
                      w.parts.removeIf([&](const Part &candidate) { return candidate.uid == part.uid; });
                  for (const auto &[offset, id] : pendingCut.blocks)
                      w.put(b.lo + offset, 0);
              } else if (op == 2) {
                  QVector<Pos> remove;
                  w.visit(b, [&](Pos p, Id) { remove.append(p); });
                  for (auto p : remove)
                      w.put(p, 0);
              } else
                  shape(b, Tool::Box, op == 4, [this](Pos p) { w.put(p, v->selected); });
          });
    // Canceling the hidden-layer prompt must preserve the previous clipboard as well as the world.
    if (op == 1 && w.revision != revision) {
        v->clipboard = std::move(pendingCut);
        v->includeAir = false;
        v->includeParts = true;
        notify(number(v->clipboard.blocks.size()) + " blocks cut");
    }
}
void Editor::move(Pos by) {
    if (!w.selection)
        return;
    auto b = *w.selection;
    if (!legal(b.lo + by) || !legal(b.hi + by)) {
        notify("Destination is outside the coordinate limits");
        return;
    }
    if (w.count > 8000000 && b.volume() > 32000000) {
        notify("Move a smaller region");
        return;
    }
    apply("Move", [&] {
        Pattern p;
        p.copy(w, b);
        moveParts(w, b, by);
        removeEntities(w, b);
        w.active->transferred = b;
        w.intent.mark(b, false);
        for (auto &[q, _] : p.blocks)
            w.put(b.lo + q, 0);
        p.stamp(w, b.lo + by, false, false);
        w.selection = Box(b.lo + by, b.hi + by);
    });
}
void Editor::transform(Transform t) {
    if (v->tool == Tool::Paste) {
        try {
            v->clipboard.transform(t);
        } catch (const std::exception &e) {
            warning(this, e.what());
            return;
        }
        options();
        v->refreshHover();
        v->update();
        return;
    }
    if (!w.selection) {
        // Rotate the state the user sees, including an automatically
        // selected half or wall variant. An in-place merge isn't a new item.
        bool preview = v->over && v->tool == Tool::Build && v->singleBrush() && v->brushId &&
                       !v->mergeSource && !v->sampling && !v->erasing;
        auto id = resolvedState(preview ? v->brushId : v->selected);
        auto next = transformState(id, t);
        if (next == id) {
            notify(pretty(id) +
                   (t == Transform::Rotate ? " has no other rotation" : " is symmetric on this axis"));
            return;
        }
        use(next);
        auto hint = placementHint(next);
        notify(pretty(next) + (hint.isEmpty() ? QString() : "   ·   " + hint));
        return;
    }
    auto b = *w.selection;
    if (w.count > 8000000 && b.volume() > 32000000) {
        notify("Transform a smaller region");
        return;
    }
    apply("Transform", [&] {
        Pattern p;
        p.copy(w, b);
        const auto offset = transformOffset(w, b, t, sourcePart(w, b));
        transformParts(w, b, t, offset);
        removeEntities(w, b);
        w.active->transferred = b;
        w.intent.mark(b, false);
        for (auto &[q, _] : p.blocks)
            w.put(b.lo + q, 0);
        p.transform(t);
        Pos origin = b.lo + offset;
        p.stamp(w, origin, false, false);
        w.selection = Box(origin, origin + p.size - 1);
    });
}
void Editor::stack(bool linked) {
    if (!w.selection) {
        notify("Select a region first  ·  V");
        return;
    }
    const auto source = *w.selection;
    const auto index = sourcePart(w, source);
    QDialog d(this);
    d.setObjectName("stackDialog");
    d.setWindowTitle("Stack copies");
    d.setMinimumWidth(390);
    auto l = makeLayout<QVBoxLayout>(&d, 12, 20);
    l->addWidget(label("Repeat  " + dims(source.size()), "heading"));
    auto form = new QFormLayout;
    l->addLayout(form);
    auto axis = new QComboBox;
    axis->addItems({"+X", "−X", "+Y", "−Y", "+Z", "−Z"});
    auto n = spin(1, 1024, 3), gap = spin(0, 10000, 0);
    form->addRow("Direction", axis);
    form->addRow("Copies", n);
    form->addRow("Gap in blocks", gap);
    auto link = new QCheckBox("Link copies to a named source");
    link->setChecked(linked);
    l->addWidget(link);
    auto name =
        new QLineEdit(index >= 0 ? w.parts.at(index).name : "Part " + QString::number(w.parts.size() + 1));
    name->setObjectName("sourceName");
    name->setPlaceholderText("Source name");
    name->setMaxLength(80);
    name->setReadOnly(index >= 0);
    l->addWidget(name);
    auto preview = label("", "muted");
    preview->setWordWrap(true);
    l->addWidget(preview);
    dialogBtns(d, l, "Stack");
    auto ok = d.findChild<QPushButton *>("export");
    auto changed = [&] {
        name->setVisible(link->isChecked());
        try {
            auto result = stackLayout(source, axis->currentIndex(), n->value(), gap->value());
            auto summary = QString("%1 sections  ·  %2 blocks overall")
                               .arg(n->value() + 1)
                               .arg(dims(result.extent.size()));
            preview->setText(summary +
                             (link->isChecked()
                                  ? "\nCopies need empty space. Review and apply changes from Parts."
                                  : "\nExisting blocks at occupied destinations will be replaced."));
            ok->setEnabled(!link->isChecked() || !name->text().trimmed().isEmpty());
        } catch (const std::exception &ex) {
            preview->setText(ex.what());
            ok->setEnabled(false);
        }
    };
    connect(axis, &QComboBox::currentIndexChanged, &d, changed);
    for (auto s : {n, gap})
        connect(s, &QSpinBox::valueChanged, &d, changed);
    connect(link, &QCheckBox::toggled, &d, changed);
    connect(name, &QLineEdit::textChanged, &d, changed);
    changed();
    if (!d.exec() || !ok->isEnabled())
        return;
    auto revision = w.revision;
    apply("Stack", [&] {
        stackCopies(w, source, axis->currentIndex(), n->value(), gap->value(),
                    link->isChecked() ? name->text().trimmed() : QString());
    });
    if (link->isChecked() && revision != w.revision) {
        showParts();
        partsPanel->choose(sourcePart(w, source));
        notify("Source selected  ·  Review changes in Parts");
    }
}
void Editor::replace() {
    Box b = w.selection.value_or(w.bounds());
    QHash<Id, qint64> counts;
    w.visit(b, [&](Pos, Id id) { ++counts[id]; });
    if (counts.empty()) {
        notify("No blocks to replace");
        return;
    }
    QDialog dlg(this);
    dlg.setWindowTitle("Replace material");
    dlg.setObjectName("replaceDialog");
    dlg.resize(540, 300);
    auto l = makeLayout<QVBoxLayout>(&dlg, 12, 18);
    l->addWidget(label(w.selection ? "Within selection" : "Across entire project", "heading"));
    auto box = new QComboBox;
    box->setMinimumWidth(360);
    box->setSizeAdjustPolicy(QComboBox::AdjustToMinimumContentsLengthWithIcon);
    box->setEditable(true);
    box->setInsertPolicy(QComboBox::NoInsert);
    box->completer()->setFilterMode(Qt::MatchContains);
    auto ids = counts.keys();
    std::sort(ids.begin(), ids.end(), [](Id a, Id b) { return nameOf(a) < nameOf(b); });
    for (Id id : ids)
        box->addItem(assets.icon(id), nameOf(id), id);
    l->addWidget(box);
    auto all = new QCheckBox("Match all states of this block");
    l->addWidget(all);
    auto target = row(l);
    auto thumbnail = label("");
    thumbnail->setPixmap(
        assets.icon(v->selected).scaled(32, 32, Qt::KeepAspectRatio, Qt::SmoothTransformation));
    target->addWidget(thumbnail);
    target->addWidget(label("Replace with " + pretty(v->selected)), 1);
    auto preserve = new QCheckBox("Preserve compatible states across materials");
    preserve->setChecked(true);
    l->addWidget(preserve);
    auto summary = label("", "muted");
    summary->setWordWrap(true);
    l->addWidget(summary);
    dialogBtns(dlg, l, "Replace");
    auto ok = dlg.findChild<QPushButton *>("export");
    QHash<Id, Id> changes;
    auto preview = [&] {
        changes.clear();
        ok->setEnabled(false);
        int index = box->findText(box->currentText());
        if (index < 0) {
            summary->setText("Choose a block from the list.");
            return;
        }
        Id source = Id(box->itemData(index).toUInt());
        qint64 count = 0;
        QSet<Id> variants;
        bool same = base(nameOf(source)) == base(nameOf(v->selected));
        preserve->setEnabled(!same);
        try {
            for (auto id : ids) {
                if (id != source && (!all->isChecked() || base(nameOf(id)) != base(nameOf(source))))
                    continue;
                Id next = preserve->isChecked() ? replaceState(id, v->selected) : v->selected;
                variants.insert(next);
                if (next != id) {
                    count += counts.value(id);
                    changes.insert(id, next);
                }
            }
            summary->setText(number(count) + " blocks will change  ·  " + number(variants.size()) +
                             (variants.size() == 1 ? " resulting state" : " resulting states") +
                             (same ? "\nSame material uses the exact selected state." : ""));
            ok->setEnabled(!changes.empty());
        } catch (const std::exception &e) {
            summary->setText(e.what());
        }
    };
    connect(box, &QComboBox::currentTextChanged, &dlg, preview);
    for (auto check : {all, preserve})
        connect(check, &QCheckBox::toggled, &dlg, preview);
    preview();
    if (!dlg.exec() || !ok->isEnabled())
        return;
    apply("Replace", [&] {
        w.visit(b, [&](Pos p, Id id) {
            if (auto it = changes.constFind(id); it != changes.cend()) {
                auto tile = compatibleTile(id, *it, w.tile(p));
                w.put(p, *it, tile ? &*tile : nullptr);
            }
        });
    });
}
void Editor::showSelection() {
    QDialog dlg(this);
    dlg.setObjectName("boundsDialog");
    dlg.setWindowTitle("Selection bounds");
    auto l = makeLayout<QVBoxLayout>(&dlg, 12, 20);
    auto b = w.selection.value_or(w.bounds());
    if (!b.valid())
        b = v->planeBox();
    auto grid = new QGridLayout;
    l->addLayout(grid);
    QSpinBox *lo[3], *hi[3], *size[3];
    grid->addWidget(label("First corner", "muted"), 1, 0);
    grid->addWidget(label("Opposite corner", "muted"), 2, 0);
    grid->addWidget(label("Size in blocks", "heading"), 3, 0);
    for (int i = 0; i < 3; i++) {
        grid->addWidget(label(QString("XYZ").mid(i, 1), "heading"), 0, i + 1, Qt::AlignCenter);
        grid->addWidget(lo[i] = spin(-30000000, 30000000, b.lo[i]), 1, i + 1);
        grid->addWidget(hi[i] = spin(-30000000, 30000000, b.hi[i]), 2, i + 1);
        grid->addWidget(size[i] = spin(1, 60000001, b.size()[i]), 3, i + 1);
        size[i]->setObjectName("size" + QString("XYZ").mid(i, 1));
        for (auto corner : {lo[i], hi[i]})
            connect(corner, &QSpinBox::valueChanged, &dlg, [&, i] {
                QSignalBlocker stop(size[i]);
                size[i]->setValue(1 + std::abs(hi[i]->value() - lo[i]->value()));
            });
        connect(size[i], &QSpinBox::valueChanged, &dlg, [&, i](int value) {
            int dir = hi[i]->value() < lo[i]->value() ? -1 : 1;
            hi[i]->setValue(lo[i]->value() + dir * (value - 1));
            QSignalBlocker stop(size[i]);
            size[i]->setValue(1 + std::abs(hi[i]->value() - lo[i]->value()));
        });
    }
    l->addWidget(label("Changing size keeps the first corner fixed.", "tiny"));
    dialogBtns(dlg, l, "Select");
    if (dlg.exec()) {
        Pos a{}, c{};
        for (int i = 0; i < 3; i++) {
            a[i] = lo[i]->value();
            c[i] = hi[i]->value();
        }
        setSelection(Box(a, c));
    }
}
void Editor::pasteAt() {
    if (v->clipboard.empty()) {
        notify("Copy or insert a build first");
        return;
    }
    auto &pattern = v->clipboard;
    QDialog d(this);
    d.setObjectName("pasteAtDialog");
    d.setWindowTitle("Place by coordinates");
    auto l = makeLayout<QVBoxLayout>(&d, 12, 20);
    l->addWidget(label("Minimum corner    ·    " + dims(pattern.size), "heading"));
    auto fields = row(l);
    Pos initial = v->over ? v->focus : v->planeOrigin;
    QSpinBox *xyz[3];
    for (int a = 0; a < 3; ++a) {
        auto axis = QString("XYZ").mid(a, 1);
        fields->addWidget(label(axis));
        auto n = xyz[a] = spin(-30000000, 30000001 - pattern.size[a], initial[a]);
        n->setObjectName("paste" + axis);
        n->setKeyboardTracking(false);
        fields->addWidget(n);
    }
    auto origin = [&] { return Pos(xyz[0]->value(), xyz[1]->value(), xyz[2]->value()); };
    auto impact = label("", "muted");
    impact->setObjectName("pasteImpact");
    l->addWidget(impact);
    dialogBtns(d, l, "Place");
    auto ok = d.findChild<QPushButton *>("export");
    auto change = [&] {
        auto to = origin();
        Box b(to, to + pattern.size - 1);
        bool clip = v->cut && b.hi.y > v->planeOrigin.y;
        ok->setEnabled(!clip);
        if (clip) {
            impact->setText("Raise the clip plane to place this build.");
            return;
        }
        qint64 overlaps = 0, clear = 0, protectedCount = 0;
        auto inspect = [&](Pos q, Id id) {
            if (isProtected(v->survey.get(), q) &&
                resolvedState(v->survey->terrain.get(q)) != resolvedState(id))
                ++protectedCount;
            if (id && v->visibleBlock(q) && v->visibleBlock(q) != id)
                ++overlaps;
        };
        for (auto &[p, id] : pattern.blocks)
            inspect(p + to, id);
        auto countClear = [&](Pos q, Id) {
            if (!pattern.blocks.contains(q - to) && (v->includeAir || pattern.intent.clears(q - to))) {
                ++clear;
                if (isProtected(v->survey.get(), q))
                    ++protectedCount;
            }
        };
        if (v->includeAir || !pattern.intent.empty()) {
            w.visit(b, countClear);
            if (v->survey)
                v->survey->terrain.visit(b, [&](Pos q, Id id) {
                    if (!w.get(q) && !w.intent.clears(q))
                        countClear(q, id);
                });
        }
        impact->setText(QString("%1 blocks     ·     %2 parts     ·     %3 objects\n%4 overwrites     ·     "
                                "%5 excavations     ·     %6 protected")
                            .arg(pattern.blocks.size())
                            .arg(v->includeParts ? pattern.parts.size() : 0)
                            .arg(pattern.entities.list.size())
                            .arg(overlaps)
                            .arg(clear)
                            .arg(protectedCount));
        ok->setEnabled(!protectedCount);
    };
    for (auto n : xyz)
        connect(n, &QSpinBox::valueChanged, &d, change);
    change();
    if (!d.exec() || !ok->isEnabled())
        return;
    auto revision = w.revision;
    apply("Place by coordinates", [&] {
        pattern.stamp(w, origin(), v->includeAir, true, v->includeParts);
        w.selection = Box(origin(), origin() + pattern.size - 1);
    });
    if (w.revision != revision) {
        chooseTool(Tool::Select);
        v->fit(false);
    }
}

void Editor::moveBy() {
    if (!w.selection) {
        notify("Select a region first  ·  V");
        return;
    }
    QDialog dlg(this);
    dlg.setWindowTitle("Move by offset");
    auto l = makeLayout<QVBoxLayout>(&dlg, 12, 20);
    auto r = row(l);
    QSpinBox *delta[3];
    for (int i = 0; i < 3; i++) {
        r->addWidget(label(QString("XYZ").mid(i, 1)));
        auto b = *w.selection;
        r->addWidget(delta[i] = spin(-30000000 - b.lo[i], 30000000 - b.hi[i], 0));
    }
    auto dest = label("", "muted");
    l->addWidget(dest);
    auto offset = [&] { return Pos(delta[0]->value(), delta[1]->value(), delta[2]->value()); };
    auto changed = [&] { dest->setText("New origin    " + coords(w.selection->lo + offset())); };
    for (auto s : delta)
        connect(s, &QSpinBox::valueChanged, &dlg, changed);
    changed();
    dialogBtns(dlg, l, "Move");
    if (dlg.exec() && offset() != Pos(0))
        move(offset());
}
void Editor::showStates() {
    QDialog d(this);
    d.setWindowTitle("Block state");
    d.setMinimumWidth(465);
    auto l = makeLayout<QVBoxLayout>(&d, 10, 20);
    auto header = row(l);
    auto image = label("");
    image->setFixedSize(40, 40);
    header->addWidget(image);
    auto title = label("", "heading");
    title->setTextFormat(Qt::PlainText);
    header->addWidget(title, 1);
    auto edit = named(new QLineEdit(nameOf(v->selected)), "blockState");
    edit->setAccessibleName("Block ID and properties");
    edit->setMinimumWidth(390);
    edit->setCursorPosition(0);
    edit->setClearButtonEnabled(true);
    l->addWidget(edit);
    auto reset = button("Use defaults", [edit] {
        edit->setText(base(edit->text().trimmed()));
        edit->setFocus();
    });
    reset->setAutoDefault(false);
    header->addWidget(reset);
    auto form = makeLayout<QVBoxLayout>(nullptr, 8);
    l->addLayout(form);
    auto feedback = label("", "tiny");
    feedback->setTextFormat(Qt::PlainText);
    feedback->setWordWrap(true);
    l->addWidget(feedback);
    auto allow = new QCheckBox("Use this unverified state anyway");
    l->addWidget(allow);
    auto actions = row(l);
    actions->addStretch();
    actions->addWidget(button("Cancel", [&] { d.reject(); }));
    auto apply = button(
        "Use block",
        [&] {
            try {
                use(block(edit->text().trimmed()));
                d.accept();
            } catch (const std::exception &ex) {
                feedback->setText(ex.what());
            }
        },
        {}, "export");
    apply->setDefault(true);
    actions->addWidget(apply);

    // Check names against the registry without interning every incomplete
    // keystroke as a permanent block ID. Keep the form and raw text in sync.
    QMap<QString, QComboBox *> boxes;
    QString current;
    auto update = [&] {
        static const QRegularExpression valid(
            R"(^([a-z0-9_.-]+:)?[a-z0-9_./-]+(\[[a-z0-9_]+=[a-z0-9_.-]+(,[a-z0-9_]+=[a-z0-9_.-]+)*\])?$)");
        QString value = edit->text().trimmed();
        if (!value.contains(':'))
            value.prepend("minecraft:");
        auto key = base(value);
        auto props = properties(value);
        bool syntax = valid.match(value).hasMatch() && value.count('=') == props.size();
        bool air = key == "minecraft:air" || key == "minecraft:cave_air" || key == "minecraft:void_air";
        auto issue = !syntax
                         ? QString("Enter an ID such as minecraft:oak_log[axis=x]. Use each property once.")
                     : air ? QString("Choose Erase to remove blocks.")
                           : stateProblem(value);
        if (key != current) {
            current = key;
            boxes.clear();
            clearLayout(form);
            auto it =
                std::ranges::find_if(std::as_const(assets.catalog), [&](Id id) { return nameOf(id) == key; });
            image->setVisible(it != assets.catalog.cend());
            title->setText(it == assets.catalog.cend() ? "Block ID" : pretty(*it));
            if (it != assets.catalog.cend()) {
                image->setPixmap(
                    assets.icon(*it).scaled(40, 40, Qt::KeepAspectRatio, Qt::SmoothTransformation));
                auto options = assets.options(*it);
                for (auto k : options.keys()) {
                    auto r = row(form);
                    r->addWidget(label(k, "muted"), 1);
                    auto combo = boxes[k] = new QComboBox;
                    combo->setAccessibleName(k);
                    for (auto option : options.value(k).toArray())
                        combo->addItem(option.toString());
                    r->addWidget(combo, 1);
                    connect(combo, &QComboBox::currentTextChanged, &d, [&] {
                        auto edited = properties(edit->text().trimmed());
                        for (auto [k, field] : boxes.asKeyValueRange())
                            if (field->currentIndex() >= 0)
                                edited[k] = field->currentText();
                        edit->setText(state(current, edited));
                    });
                }
            }
        }
        for (auto [k, field] : boxes.asKeyValueRange()) {
            const QSignalBlocker stop(field);
            field->setEnabled(syntax);
            field->setPlaceholderText(props.value(k));
            field->setCurrentIndex(props.contains(k) ? field->findText(props[k]) : 0);
        }
        reset->setEnabled(value.contains('['));
        bool unverified = syntax && !air && !issue.isEmpty();
        allow->setVisible(unverified);
        apply->setEnabled(issue.isEmpty() || (unverified && allow->isChecked()));
        feedback->setStyleSheet(issue.isEmpty() ? "" : "color:#ffb5a4;");
        feedback->setText(
            !issue.isEmpty() ? issue
            : props.isEmpty()
                ? "Choose properties or type a full block ID above."
                : "Explicit properties take priority over automatic orientation in the editor.");
    };
    connect(edit, &QLineEdit::textChanged, &d, [&] {
        allow->setChecked(false);
        update();
    });
    connect(allow, &QCheckBox::toggled, &d, update);
    update();
    edit->setFocus();
    d.exec();
}
void Editor::showProperties() {
    QDialog d(this);
    d.setWindowTitle("Project details");
    auto l = makeLayout<QVBoxLayout>(&d, 10, 20);
    auto name = new QLineEdit(w.title), author = new QLineEdit(w.author);
    auto description = new QPlainTextEdit(w.description);
    description->setTabChangesFocus(true);
    description->setFixedHeight(94);
    description->setPlaceholderText("What is this build for?");
    name->setPlaceholderText("Enter a build name");
    name->setCursorPosition(0);
    author->setCursorPosition(0);
    name->setMinimumWidth(360);
    name->setMaxLength(100);
    auto version = spin(1, 999999, w.dataVersion);
    for (auto [text, widget] : QList<QPair<QString, QWidget *>>{{"Build name", name},
                                                                {"Author", author},
                                                                {"Description", description},
                                                                {"Minecraft data version", version}}) {
        widget->setAccessibleName(text);
        l->addWidget(label(text, "muted"));
        l->addWidget(widget);
    }
    l->addWidget(label("Changing the version does not translate block IDs.", "tiny"));
    dialogBtns(d, l);
    auto apply = d.findChild<QPushButton *>("export");
    auto validate = [&] { apply->setEnabled(!name->text().trimmed().isEmpty()); };
    connect(name, &QLineEdit::textChanged, &d, validate);
    validate();
    if (d.exec() && !name->text().trimmed().isEmpty() &&
        (name->text().trimmed() != w.title || author->text() != w.author ||
         description->toPlainText() != w.description || version->value() != w.dataVersion)) {
        w.title = name->text().trimmed();
        w.author = author->text();
        w.description = description->toPlainText();
        w.dataVersion = version->value();
        metaDirty = true;
        updateUi();
    }
}
void Editor::showMaterials() {
    showPlanMaterials(*this);
}
void Editor::load(World data, QString path) {
    play.leave();
    v->cancel();
    v->clearRoute();
    siteContext(data);
    leaveTeam(*this);
    w = std::move(data);
    libraryRevision = -1;
    assistPanel->reset();
    v->showTerrain = true;
    v->syncSurvey();
    projectPath = path;
    saved = 0;
    metaDirty = false;
    if (recovery)
        recovery->clear();
    toastTimer.stop();
    toast->hide();
    v->resetPlanes();
    v->hoverChanged();
    showParts(false);
    v->reset();
    chooseTool(Tool::Build);
    updateUi(true);
}
void Editor::open(QString path, bool insert) {
    if (path.isEmpty()) {
        QFileDialog dialog(this, insert ? "Insert build" : "Open build",
                           QSettings().value("lastDirectory", instanceDir() + "/schematics").toString(),
                           filters);
        dialog.setFileMode(QFileDialog::ExistingFile);
        auto urls = dialog.sidebarUrls();
        for (auto dir : {"/schematics", "/config/axiom/blueprints"})
            urls << QUrl::fromLocalFile(instanceDir() + dir);
        dialog.setSidebarUrls(urls);
        if (!dialog.exec())
            return;
        path = dialog.selectedFiles().value(0);
    }
    if (!insert && path.endsWith(".plan.json", Qt::CaseInsensitive)) {
        assistPanel->reviewFile(path);
        return;
    }
    if (path.isEmpty() || (!insert && !confirm()))
        return;
    try {
        auto data = loadFile(path);
        if (data.extensions.value("ImportWarnings").value("ScheduledUpdates") &&
            QMessageBox::warning(
                this, "Scheduled updates",
                "The original contains scheduled block or fluid updates. Strata edits a static copy and "
                "cannot reproduce those events. Keep the original file. Continue?",
                QMessageBox::Yes | QMessageBox::Cancel, QMessageBox::Cancel) != QMessageBox::Yes)
            return;
        if (!testing)
            QSettings().setValue("lastDirectory", QFileInfo(path).absolutePath());
        if (insert) {
            auto bounds = selectionBounds(data);
            if (!bounds.valid() || data.count > 8000000)
                fail("Choose a nonempty build up to eight million blocks");
            v->clipboard.copy(data, bounds, true);
            v->includeParts = true;
            v->includeAir = false;
            chooseTool(Tool::Paste);
            notify("Click to place  ·  R rotates  ·  Esc cancels");
        } else {
            bool native = path.endsWith(".strata", Qt::CaseInsensitive);
            load(std::move(data), native ? path : QString());
            notify(native ? "Project opened" : "Imported " + number(w.count) + " blocks");
        }
    } catch (const std::exception &e) {
        warning(this, e.what());
    }
}
static QString filename(QString name) {
    return name.replace(QRegularExpression("[^a-zA-Z0-9._ -]"), "_").left(140);
}
void Editor::exportTo(QString suffix, bool selection, bool direct, bool changesOnly) {
    if (selection && !w.selection) {
        notify("Select a region first  ·  V");
        return;
    }
    World package;
    auto area = selection ? *w.selection : deliveryBounds(w);
    try {
        if (changesOnly) {
            if (hasInstalledObjects(w))
                fail("Installed objects need a fresh survey. Issue reviewed changes from Plan → Construction "
                     "progress.");
            auto report = siteChanges(w, area, &package);
            if (!report.blocked.empty())
                fail("Protected cells or existing objects would be affected.");
            if (!report.total())
                fail("No remaining changes on this site.");
            auto site = siteContext(w);
            validateSurveySupports(site->terrain, package, site->protectedAreas);
            auto checks = checkBuild(package, area, false, CheckScope::Contextual,
                                     [&](Pos p) { return siteBlock(package, site.get(), p); });
            if (checks.count &&
                QMessageBox::warning(
                    this, "Site checks",
                    QString("%1 findings with survey support. First at %2\n%3\nExport anyway?")
                        .arg(checks.count)
                        .arg(coords(checks.issues.first().pos), checks.issues.first().reason),
                    QMessageBox::Yes | QMessageBox::Cancel, QMessageBox::Cancel) != QMessageBox::Yes)
                return;
            area = deliveryBounds(package);
        } else if (suffix != "png" && !confirmExportStates(*this, area))
            return;
    } catch (const std::exception &ex) {
        warning(this, ex.what());
        return;
    }
    if (suffix != "png") {
        try {
            const World &data = changesOnly ? package : w;
            auto removals = clearCount(data, area);
            if (removals) {
                QMessageBox review(QMessageBox::Question, "Review clear cells",
                                   "Placement can remove existing blocks in " + number(removals) +
                                       " empty cells.",
                                   QMessageBox::Cancel, this);
                review.setInformativeText("Check the placement origin and use a disposable target copy. To "
                                          "keep existing blocks, change Placement instructions in Plan.");
                auto proceed = review.addButton("Continue export", QMessageBox::AcceptRole);
                review.setDefaultButton(QMessageBox::Cancel);
                review.exec();
                if (review.clickedButton() != proceed)
                    return;
            }
        } catch (const std::exception &ex) {
            warning(this, ex.what());
            return;
        }
    }
    auto folder = direct ? instanceDir() + (suffix == "bp" ? "/config/axiom/blueprints" : "/schematics")
                         : QSettings().value("exportFolder", QDir::homePath()).toString();
    if (direct && !QDir(folder).exists()) {
        warning(this, "Mod directory not found. Use Export to choose a location.");
        return;
    }
    auto path = QFileDialog::getSaveFileName(this, "Export " + suffix,
                                             folder + "/" + filename(w.title) + "." + suffix,
                                             QString("*.%1").arg(suffix));
    if (path.isEmpty())
        return;
    if (!path.endsWith("." + suffix, Qt::CaseInsensitive)) {
        path += "." + suffix;
        if (QFile::exists(path) &&
            QMessageBox::question(this, "Replace file?", "Replace " + path + "?") != QMessageBox::Yes)
            return;
    }
    try {
        auto img = v->renderImage();
        if (suffix == "png") {
            if (!img.save(path))
                fail("Could not save PNG");
        } else
            writeFile(changesOnly ? package : w, path, area, img);
        if (!direct)
            QSettings().setValue("exportFolder", QFileInfo(path).absolutePath());
        notify("Exported " + QFileInfo(path).fileName());
    } catch (const std::exception &e) {
        warning(this, e.what());
    }
}
bool Editor::save(bool as) {
    v->finishStroke();
    QString path = projectPath;
    if (as || path.isEmpty()) {
        path = QFileDialog::getSaveFileName(this, "Save Strata project",
                                            QSettings().value("saveFolder", QDir::homePath()).toString() +
                                                "/" + filename(w.title) + ".strata",
                                            "Strata project (*.strata)");
        if (path.isEmpty())
            return false;
        if (!path.endsWith(".strata", Qt::CaseInsensitive)) {
            path += ".strata";
            if (QFile::exists(path) &&
                QMessageBox::question(this, "Replace project?", "Replace " + path + "?") != QMessageBox::Yes)
                return false;
        }
    }
    try {
        writeFile(w, path, deliveryBounds(w));
        projectPath = path;
        saved = w.revision;
        metaDirty = false;
        if (recovery)
            recovery->clear();
        updateUi();
        notify("Saved " + QFileInfo(path).fileName());
        if (!testing)
            QSettings().setValue("saveFolder", QFileInfo(path).absolutePath());
        return true;
    } catch (const std::exception &e) {
        warning(this, e.what());
        return false;
    }
}
bool Editor::confirm() {
    v->finishStroke();
    if (!modified() || testing)
        return true;
    auto answer = QMessageBox::question(this, "Unsaved changes", "Save changes to " + w.title + "?",
                                        QMessageBox::Save | QMessageBox::Discard | QMessageBox::Cancel,
                                        QMessageBox::Save);
    return answer == QMessageBox::Discard || (answer == QMessageBox::Save && save());
}
void Editor::dragEnterEvent(QDragEnterEvent *e) {
    if (e->mimeData()->hasUrls())
        e->acceptProposedAction();
}
void Editor::dropEvent(QDropEvent *e) {
    auto urls = e->mimeData()->urls();
    if (!urls.empty() && urls.first().isLocalFile()) {
        open(urls.first().toLocalFile());
        e->acceptProposedAction();
    }
}
void Editor::shortcuts() {
    auto key = [&](QString seq, std::function<void()> fn) {
        auto s = new QShortcut(QKeySequence(seq), this);
        s->setAutoRepeat(false);
        connect(s, &QShortcut::activated, this, fn);
    };
    key("Ctrl+K", [this] { assistPanel->open(); });
    key("Ctrl+S", [this] { save(); });
    key("Ctrl+Shift+S", [this] { save(true); });
    key("Ctrl+O", [this] { open(); });
    key("Ctrl+N", [this] {
        if (confirm())
            load(World{});
    });
    key("Ctrl+Q", [this] { close(); });
    key("Ctrl+M", [this] { showMaterials(); });
    key("Ctrl+Shift+M", [this] { showBuildChecks(*this); });
    key("Ctrl+Shift+P", [this] { showPalettes(*this); });
    key("Ctrl+L", [this] { showLayerPlan(*this); });
    key("Ctrl+G", [this] { namePart(); });
    key("Ctrl+D", [this] { moveBy(); });
    key("Ctrl+R", [this] { replace(); });
    key("F1", [this] { showGuide(); });
    key("F11", [this] { isFullScreen() ? showNormal() : showFullScreen(); });
}
bool Editor::eventFilter(QObject *obj, QEvent *e) {
    if (obj == v && e->type() == QEvent::Resize) {
        arrange();
        if (!isVisible() && !play.active())
            v->initialView();
    }
    if (play.active())
        return play.filter(obj, e);
    // Holding Alt to look with the right mouse button must not turn E
    // into the Edit menu shortcut.
    if (obj == v && e->type() == QEvent::ShortcutOverride && v->orbit &&
        static_cast<QKeyEvent *>(e)->key() == Qt::Key_E) {
        e->accept();
        return true;
    }
    if (obj == v && e->type() == QEvent::ShortcutOverride && (v->dragging || v->movingDetail >= 0)) {
        // Save already finalizes a pending stroke before writing.
        auto key = static_cast<QKeyEvent *>(e);
        if (v->dragging && key->key() == Qt::Key_S && key->modifiers().testFlag(Qt::ControlModifier))
            return false;
        // Keep the stroke atomic. A window shortcut can otherwise open a
        // dialog or change the active workplane while the mouse is down.
        e->accept();
        return true;
    }
    if (obj == v && (e->type() == QEvent::KeyPress || e->type() == QEvent::KeyRelease)) {
        auto key = static_cast<QKeyEvent *>(e);
        Qt::KeyboardModifier modifier = key->key() == Qt::Key_Shift     ? Qt::ShiftModifier
                                        : key->key() == Qt::Key_Alt     ? Qt::AltModifier
                                        : key->key() == Qt::Key_Control ? Qt::ControlModifier
                                                                        : Qt::NoModifier;
        if (modifier && !key->isAutoRepeat() && !v->dragging) {
            auto mods = key->modifiers();
            mods.setFlag(modifier, e->type() == QEvent::KeyPress);
            v->refreshHover(mods);
            v->update();
        }
    }
    if (e->type() != QEvent::KeyPress)
        return false;
    auto k = static_cast<QKeyEvent *>(e);
    int code = k->key();
    if (auto spinBox = qobject_cast<QAbstractSpinBox *>(obj);
        spinBox && spinBox->window() == this && (code == Qt::Key_Return || code == Qt::Key_Enter)) {
        spinBox->interpretText();
        v->setFocus();
        return true;
    }
    if (obj == search && code == Qt::Key_Down && !library->items.empty()) {
        library->setFocus(Qt::TabFocusReason);
        library->highlightItem(0);
        return true;
    }
    if ((obj == search || obj == layer || obj == library || obj == hotbar) && code == Qt::Key_Escape) {
        v->setFocus();
        return true;
    }
    if (obj != v) {
        auto widget = qobject_cast<QWidget *>(obj);
        if (widget && widget->window() == this && code == Qt::Key_Escape &&
            !QApplication::activePopupWidget()) {
            v->setFocus();
            return true;
        }
        return false;
    }
    if (k->isAutoRepeat() && (v->ignoreRepeats.contains(code) || v->held.contains(code)))
        return true;
    if (!k->isAutoRepeat())
        v->ignoreRepeats.remove(code);
    if (v->dragging &&
        (code == Qt::Key_Escape || (code == Qt::Key_Z && k->modifiers().testFlag(Qt::ControlModifier)))) {
        v->cancel();
        v->ignoreRepeats.insert(code);
        updateUi();
        notify("Stroke canceled");
        return true;
    }
    if ((v->orbit || v->pan || v->dragging) && !(v->freeCam && code == Qt::Key_Escape))
        return false;
    if (k->modifiers() & Qt::ControlModifier) {
        switch (code) {
        case Qt::Key_A:
            setSelection(selectionBounds(w));
            break;
        case Qt::Key_C:
            selectionOp(0);
            break;
        case Qt::Key_X:
            selectionOp(1);
            break;
        case Qt::Key_V:
            chooseTool(Tool::Paste);
            break;
        case Qt::Key_Z:
        case Qt::Key_Y:
            undo(code == Qt::Key_Y || k->modifiers().testFlag(Qt::ShiftModifier));
            break;
        default:
            return false;
        }
        return true;
    }
    if (v->flightKey(k))
        return false;
    if (code >= Qt::Key_1 && code <= Qt::Key_9) {
        hotbar->choose(code - Qt::Key_1, false);
        return true;
    }
    if (code >= Qt::Key_A && code <= Qt::Key_Z && letters.contains(QChar(code))) {
        chooseTool(Tool(letters.indexOf(QChar(code))));
        return true;
    }
    switch (code) {
    case Qt::Key_M:
        if (!k->isAutoRepeat())
            soundAction->trigger();
        break;
    case Qt::Key_Escape:
        if (k->isAutoRepeat())
            break;
        if (v->movingDetail >= 0 || v->dragging)
            v->cancel();
        else if (!v->routePath.empty() || v->routeObstacle)
            v->clearRoute();
        else if (v->anchor)
            v->cancel();
        else if (v->tool == Tool::Paste)
            chooseTool(Tool::Build);
        else
            setSelection({});
        break;
    case Qt::Key_Home:
        v->fit();
        break;
    case Qt::Key_F:
        v->fit(false);
        break;
    case Qt::Key_N:
        showSelection();
        break;
    case Qt::Key_R:
        transform(Transform::Rotate);
        break;
    case Qt::Key_X:
        transform(Transform::MirrorX);
        break;
    case Qt::Key_Z:
        transform(Transform::MirrorZ);
        break;
    case Qt::Key_Y:
        cut->click();
        break;
    case Qt::Key_G:
        selectionOp(3);
        break;
    case Qt::Key_Delete:
        selectionOp(2);
        break;
    case Qt::Key_BracketLeft:
        layer->stepDown();
        break;
    case Qt::Key_BracketRight:
        layer->stepUp();
        break;
    case Qt::Key_Slash:
        showParts(false);
        search->setFocus();
        search->selectAll();
        break;
    case Qt::Key_Left:
        move({-1, 0, 0});
        break;
    case Qt::Key_Right:
        move({1, 0, 0});
        break;
    case Qt::Key_Up:
        move({0, 0, -1});
        break;
    case Qt::Key_Down:
        move({0, 0, 1});
        break;
    case Qt::Key_PageUp:
        move({0, 1, 0});
        break;
    case Qt::Key_PageDown:
        move({0, -1, 0});
        break;
    default:
        return false;
    }
    return true;
}
