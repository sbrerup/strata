#pragma once
#include "player.h"
#include "buildplacement.h"

struct Editor;
struct View;

// One session uses the editor's viewport, live World, material palette and edit checks.
struct PlayMode {
    explicit PlayMode(Editor &editor);
    void enter();
    void leave();
    bool filter(QObject *object, QEvent *event);
    void advance(float seconds);
    void paint(QPainter &p) const;
    void aim();
    void plan();
    bool active() const { return view != nullptr; }
    bool showingPlacement() const { return !paused && repeat != Qt::LeftButton && !preview.empty(); }

    Player player;
    Aim target;
    BuildPlacement placement;
    Map<Id> preview;
    struct Chip {
        V3 position, velocity, axis;
        V2 uv;
        int texture;
        float size, spin, age, lifetime;
    };
    std::vector<Chip> chips;
    Map<Id> placed;
    std::optional<V3> restingHit;
    V3 actionDirection{};
    float previewStrength() const;
    bool usingBlock = false;
    float swing = 0, denied = 0, stride = 0, sway = 0;
    bool paused = false;

  private:
    Editor &editor;
    View *view = nullptr;
    struct Camera {
        V3 target;
        float yaw, pitch, distance;
        bool ortho, freeCam, cut;
    } previous;
    QList<QPointer<QWidget>> hidden;
    QPoint previousCursor;
    QPointF lastMouse;
    QRect mouseRange;
    V3 spawnEye;
    float spawnYaw, spawnPitch;
    int floor;
    QTimer tick, recenter;
    QElapsedTimer clock, lastJump;
    QSet<int> held;
    Qt::MouseButton repeat = Qt::NoButton;
    float delay = 0;
    int scroll = 0;
    bool canWarp = false, startWalking = false, jumpQueued = false;
    Player::Lookup visible;
    Map<Id> toggled;
    unsigned sequence = 0;
    void confirmAction(bool remove);
    void advanceChips(float seconds);

    void spawn();
    void pause();
    void resume();
    void centerMouse();
    void moveMouse(QPointF point);
    void key(QKeyEvent &event);
    void act(Qt::MouseButton button, bool initial);
    void edit(Pos p, Id id);
    void planToggle();
    void recover();
};
