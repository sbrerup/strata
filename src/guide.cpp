#include "editor.h"
#include "tutorial.h"

void Editor::showGuide() {
    QDialog d(this);
    d.setObjectName("shortcutGuide");
    d.setWindowTitle("Controls and shortcuts");
    d.resize(636, 560);
    auto layout = new QVBoxLayout(&d);
    layout->setContentsMargins(18, 16, 18, 16);
    layout->setSpacing(12);
    auto search = new QLineEdit;
    search->setPlaceholderText("Find a command or key…");
    search->setAccessibleName("Find controls");
    search->setClearButtonEnabled(true);
    search->addAction(icon("search"), QLineEdit::LeadingPosition);
    layout->addWidget(search);
    auto table = new QTreeWidget;
    table->setHeaderHidden(true);
    table->setColumnCount(2);
    table->setColumnWidth(0, 204);
    table->setRootIsDecorated(false);
    table->setIndentation(0);
    table->setAccessibleName("Keyboard and mouse controls");
    table->setItemsExpandable(false);
    table->setStyleSheet("QTreeView::item{height:30px;padding:0 6px;}");
    layout->addWidget(table, 1);
    auto group = [&](QString title, QList<QPair<QString, QString>> entries) {
        auto header = new QTreeWidgetItem(table, {title});
        header->setFirstColumnSpanned(true);
        header->setFlags(Qt::ItemIsEnabled);
        auto font = header->font(0);
        font.setBold(true);
        header->setFont(0, font);
        header->setForeground(0, QColor("#7ce7c7"));
        header->setBackground(0, QColor("#233035"));
        for (auto [input, command] : entries) {
            auto item = new QTreeWidgetItem(header, {input, command});
            item->setForeground(0, QColor("#b3cae4"));
            item->setToolTip(1, command);
        }
        header->setExpanded(true);
    };
    if (!play.active()) {
        group("Build", {{"Right click or drag", "Place a block or draw across a face"},
                        {"Left click or drag", "Break the target or erase across a face"},
                        {"Alt + left click", "Sample a block and its exact state"},
                        {"Ctrl + click or drag", "Draw on the workplane through other blocks"},
                        {"Esc", "Cancel an edit or deselect. Keep the camera mode."},
                        {"B   E   P   I   K", "Build, erase, paint, pick or flood fill"},
                        {"L   U   C   O", "Line, box, cylinder or sphere · click two corners"},
                        {v->freeCam ? "Hold Q" : "Hold Shift", "Erase with Paint, Fill or a shape"},
                        {"J", "Inspect details or drag furniture"},
                        {v->freeCam ? "Q + drag" : "Shift + drag", "Change furniture height in Detail"},
                        {"1–9", "Choose a hotbar slot"},
                        {"/", "Search blocks. Enter equips the first result."},
                        {"Down, then arrow keys", "Browse search results. Enter equips a block."},
                        {"Right click or F on a tile", "Toggle a favorite"},
                        {"Ctrl+Shift+P", "Open saved palettes"}});
        group("Free cam", {{"F5", "Toggle Free cam. It starts on by default."},
                           {"WASD or arrows", "Fly horizontally"},
                           {"Space   Shift", "Rise or descend. Page Up / Down also work."},
                           {"Scroll", "Fly forward or back"},
                           {"Ctrl + scroll", "Change flight speed"},
                           {"Ctrl + arrows", "Look around"},
                           {"Q   E", "Descend or rise while dragging to look"}});
        group("Camera and workplanes",
              {{"Middle or Alt + right drag", v->freeCam ? "Look around in Build" : "Orbit in Build"},
               {"Ctrl + middle drag", "Pan in Build"},
               {"Right drag", v->freeCam ? "Look around with other tools" : "Orbit with other tools"},
               {"Middle drag", "Pan with other tools"},
               {"H then left drag", "Orbit the build"},
               {"Space + drag", "Pan outside Free cam"},
               {"Scroll", "Zoom at the pointer outside Free cam"},
               {"F   Home", "Frame the build or selection, reset view"},
               {"F2   F3   F4", "Top (XZ), front (XY), right (YZ)"},
               {"[   ]", "Move the current workplane"},
               {"Y", "Toggle Clip Y to hide upper layers"}});
        group("Selections and clipboard",
              {{"V   N", "Select two corners or enter exact bounds"},
               {"Ctrl+A", "Select all"},
               {"Arrows, Page Up / Down", "Move the selection. Hold Alt in Free cam."},
               {"Ctrl+D", "Move by an exact offset"},
               {"Ctrl+C   Ctrl+X   Ctrl+V", "Copy, cut or paste. Click to stamp repeatedly."},
               {"R   X   Z", "Rotate or mirror the paste, selection or block"},
               {"G   Delete", "Fill or clear the selected region"},
               {"Ctrl+R", "Replace a material"}});
        group("Planning", {{"Ctrl+K", "Open Strata Assist"},
                           {"Ctrl+G", "Save selection as a part"},
                           {"Ctrl+M", "Estimate materials and export CSV"},
                           {"Ctrl+Shift+M", "Check build"},
                           {"Ctrl+L", "Open the layer guide"}});
    }
    group("Play in first person", {{"F6", "Play near the pointed block or return to the editor"},
                                   {"WASD   Ctrl", "Move and sprint"},
                                   {"Mouse or arrows", "Look around"},
                                   {"F or double Space", "Switch between walking and flying"},
                                   {"Space   Shift", "Jump, climb or rise. Crouch or descend."},
                                   {"Left click", "Break the target. Hold to repeat."},
                                   {"Right click", "Place a block or open a door, trapdoor or gate"},
                                   {"Shift + right click", "Place against an interactive block"},
                                   {"Middle click", "Pick the targeted block"},
                                   {"1–9 or scroll", "Choose a hotbar slot"},
                                   {"E or /", "Find blocks in the inventory"},
                                   {"G   Home", "Toggle the temporary floor, return to start"},
                                   {"Esc", "Pause and release the mouse"},
                                   {"Esc, Enter or click", "Resume Play"}});
    QList<QPair<QString, QString>> project = {
        {"Ctrl+Z", "Undo the last edit"},
        {"Ctrl+Y or Ctrl+Shift+Z", "Redo"},
        {"Ctrl+S   Ctrl+Shift+S", "Save the project or save as a new file"},
        {"F7   Camera settings", "Set mouse sensitivity, flight speed and field of view"},
        {"F11", "Toggle fullscreen"}};
    if (audio.supported())
        project.emplaceBack("M", "Mute or enable placement sounds");
    if (!play.active())
        project.emplaceBack("Ctrl+N   Ctrl+O", "Start a new project or open a build");
    group("Project", project);
    auto empty = new QLabel("No matching controls. Try a key or a shorter word.");
    empty->setAlignment(Qt::AlignCenter);
    empty->hide();
    layout->addWidget(empty, 1);
    connect(search, &QLineEdit::textChanged, &d, [=](QString text) {
        bool any = false;
        text = text.trimmed();
        for (int i = 0; i < table->topLevelItemCount(); ++i) {
            auto header = table->topLevelItem(i);
            bool show = false;
            for (int j = 0; j < header->childCount(); ++j) {
                auto item = header->child(j);
                bool hit = header->text(0).contains(text, Qt::CaseInsensitive) ||
                           item->text(0).contains(text, Qt::CaseInsensitive) ||
                           item->text(1).contains(text, Qt::CaseInsensitive);
                item->setHidden(!hit);
                show |= hit;
            }
            header->setHidden(!show);
            any |= show;
        }
        table->setVisible(any);
        empty->setVisible(!any);
        table->scrollToTop();
    });
    auto buttons = new QDialogButtonBox(QDialogButtonBox::Close);
    if (!play.active()) {
        auto tutorial = buttons->addButton("Builder tutorial", QDialogButtonBox::HelpRole);
        connect(tutorial, &QPushButton::clicked, &d, &QDialog::accept);
    }
    for (auto b : buttons->buttons())
        if (auto push = qobject_cast<QPushButton *>(b))
            push->setAutoDefault(false);
    layout->addWidget(buttons);
    connect(buttons, &QDialogButtonBox::rejected, &d, &QDialog::reject);
    new QShortcut(QKeySequence(Qt::Key_F1), &d, [&d] { d.reject(); });
    search->setFocus();
    if (d.exec() && !play.active())
        showTutorial(*this);
}
