#pragma once
#include "view.h"
#include "icons.h"
#include "play.h"
#include "placementaudio.h"
#include "recovery.h"
class PartsPanel;
class AssistPanel;
struct Tiles : QAbstractScrollArea {
    Assets &a;
    bool hot;
    QList<Id> items;
    std::function<void(int, bool)> choose;
    std::function<void()> activated, returnToSearch;
    std::function<void(Id)> inspected;
    const QList<Id> *favorites = nullptr;
    QString emptyHint;
    int hover = -1, current = 0, highlight = -1;
    Tiles(Assets &assets, bool bar);
    int cell() const { return hot ? viewport()->width() / 9 : viewport()->width() / 5; }
    int index(QPoint p) const;
    int itemFor(Id id, bool exact) const;
    void match(QString query);
    void highlightItem(int i);
    void keyPressEvent(QKeyEvent *event) override;
    void focusInEvent(QFocusEvent *event) override;
    void focusOutEvent(QFocusEvent *event) override;
    void refresh();
    void resizeEvent(QResizeEvent *) override { refresh(); }
    void paintEvent(QPaintEvent *) override;
    void mouseMoveEvent(QMouseEvent *) override;
    void leaveEvent(QEvent *) override;
    void mousePressEvent(QMouseEvent *) override;
    bool viewportEvent(QEvent *) override;
};
// Tests keep settings in a temporary file.
std::unique_ptr<QSettings> userSettings(bool testing);

struct Editor : QMainWindow {
    Assets assets;
    World w;
    View *v;
    PlayMode play{*this};
    PlacementAudio audio;
    QAction *soundAction = nullptr;
    Tiles *library, *hotbar;
    QPushButton *doc, *cameraButton, *category;
    QAction *freeCamAction, *playAction, *sensitivityAction;
    QToolButton *undoBtn, *redoBtn, *gridBtn, *favBtn, *sunBtn;
    QList<QToolButton *> tools;
    QLabel *activeIcon, *activeName, *activeState, *count, *extent, *position, *info, *toast, *blockCount,
        *navigation;
    QLineEdit *search;
    QStackedWidget *sidebarPages;
    PartsPanel *partsPanel;
    AssistPanel *assistPanel;
    QPushButton *blocksTab, *partsTab, *assistTab;
    QFrame *floatBox;
    QVBoxLayout *controls;
    QSpinBox *layer;
    QPushButton *cut;
    QString categoryName = "All blocks", projectPath;
    QList<Id> favs;
    int slot = 0;
    qint64 saved = 0;
    bool metaDirty = false, testing = false;
    QTimer toastTimer, peerTimer;
    qint64 libraryRevision = -1;
    QList<Id> buildMaterials;
    QString sharedPath, draftPath, sharedBase;
    QStringList peerFiles;
    QMap<QString, QPair<qint64, qint64>> peerVersions;
    qint64 lastPublished = -1;
    int draftFailures = 0;
    std::unique_ptr<Recovery> recovery;
    explicit Editor(bool test = false);
    void header(QVBoxLayout *);
    void rail(QHBoxLayout *);
    void sidebar(QHBoxLayout *);
    void showParts(bool on = true);
    void namePart();
    void overlays();
    void bottom(QVBoxLayout *);
    void options();
    void filter(bool keepScroll = false);
    void undo(bool redo = false);
    void arrange();
    QString currentToolName() const;
    void chooseTool(Tool t);
    void use(Id id, bool setSlot = true);
    void favorite(Id id);
    void updateUi(bool refreshTool = false);
    void notify(QString s);
    void showStates();
    void showSelection();
    void showMaterials();
    void showGuide();
    void showSensitivity();
    void showProperties();
    void replace();
    void stack(bool linked = false);
    void moveBy();
    void pasteAt();
    void transform(Transform t);
    void selectionOp(int op);
    void move(Pos by);
    void finishEdit();
    void placementInstructions();
    void apply(QString label, std::function<void()> fn);
    void setSelection(std::optional<Box> b);
    void shortcuts();
    void load(World data, QString path = {});
    void open(QString path = {}, bool insert = false);
    void exportTo(QString suffix, bool selection = false, bool direct = false, bool changesOnly = false);
    bool save(bool as = false);
    bool confirm();
    bool modified() const { return metaDirty || saved != w.revision; }
    void closeEvent(QCloseEvent *e) override {
        play.leave();
        if (!confirm())
            e->ignore();
        else if (recovery) {
            recovery->clear();
            recovery.reset();
        }
    }
    bool eventFilter(QObject *, QEvent *) override;
    void dragEnterEvent(QDragEnterEvent *) override;
    void dropEvent(QDropEvent *) override;
};
