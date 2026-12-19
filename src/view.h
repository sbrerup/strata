#pragma once
#include "player.h"
#include "site.h"
#include <QOpenGLWidget>
#include <QOpenGLFunctions_3_3_Core>
#include <QOpenGLShaderProgram>
using Mat = glm::mat4;
// Half the (odd) run of occupied cells on a scanline of a centered brush.
// For radius r the sphere's radius through cell centers is r + 1/2.
inline int brushHalfSpan(int radius, bool round, int dy, int dz) {
    if (std::abs(dy) > radius || std::abs(dz) > radius)
        return -1;
    if (!round)
        return radius;
    int limit = radius * (radius + 1) - dy * dy - dz * dz;
    return limit < 0 ? -1 : int(std::sqrt(limit));
}
struct Hit {
    Pos p{}, n{0, 1, 0};
    bool found = false, valid = false;
    V3 point{};
    BlockBox surface{};
};
struct Vertex {
    V3 p, uv;
    V2 light;
};
struct Mesh {
    GLuint vao = 0, vbo = 0;
    int opaque = 0, total = 0;
    std::vector<QVector4D> lamps;
};
struct View : QOpenGLWidget, protected QOpenGLFunctions_3_3_Core {
    struct PlayMode *play = nullptr;
    void drawHeldBlock();
    void drawChips();
    World &w;
    SurveyRef survey;
    bool showTerrain = true;
    PlacementIntent displayedIntent;
    Id visibleBlock(Pos p) const { return showTerrain ? siteBlock(w, survey.get(), p) : w.get(p); }
    Box visibleBounds() const {
        auto b = deliveryBounds(w);
        if (showTerrain && survey) {
            auto site = survey->terrain.bounds();
            b.add(site.lo);
            b.add(site.hi);
        }
        return b;
    }
    void syncSurvey() {
        auto ref = siteContext(w);
        if (ref != survey || (ref && displayedIntent != w.intent))
            rebuild = true;
        survey = ref;
        displayedIntent = w.intent;
    }
    Assets &assets;
    Tool tool = Tool::Build;
    Id selected = block("grass_block");
    int radius = 0, heightBlocks = 1;
    int planeAxis = 1;
    Pos planeOrigin{};
    bool connectBlocks = true, pairBlocks = true, preservePaint = true, autoOrient = true;
    bool reduceMotion = false;
    void brushCells(Pos p, Id id, bool paintOnly, const std::function<void(Pos, Id)> &place,
                    bool preview = false, QString *issue = nullptr);
    void connectAt(Pos p);
    void reconcileConnections();
    bool roundBrush = false, hollow = false, mirrorX = false, mirrorZ = false, cut = false, grid = true,
         ortho = false, shadows = true, includeAir = false, includeParts = true;
    Pos mirrorTwice{}; // Twice the mirror coordinates. Odd values sit between adjacent blocks.
    bool mirrorsTool() const {
        return (mirrorX || mirrorZ) &&
               ((tool >= Tool::Build && tool <= Tool::Paint) || (tool >= Tool::Line && tool <= Tool::Sphere));
    }
    QList<Pos> peerCells, peerClashes;
    qint64 routeRevision = -1;
    QList<Pos> routePath, routeUncertain;
    std::optional<Pos> routeObstacle;
    void clearRoute() {
        routePath.clear();
        routeUncertain.clear();
        routeObstacle.reset();
        update();
    }
    Pattern clipboard;
    static constexpr int defaultSensitivity = 50, defaultFlightSpeed = 8, maxFlightSpeed = 64;
    static constexpr int defaultFieldOfView = 55, minFieldOfView = 30, maxFieldOfView = 90;
    int mouseSensitivity = defaultSensitivity, flightSpeed = defaultFlightSpeed,
        fieldOfView = defaultFieldOfView;
    float speedSteps = 0;
    // The grid, picking rays and viewport must use the same vertical field of view.
    float halfSpan() const {
        return std::tan(glm::radians(!ortho && (freeCam || play) ? float(fieldOfView) : 38.f) * .5f);
    }
    float yaw = .58f, pitch = .44f, distance = 70;
    V3 target{}, eye{}, forward{}, right{}, up{};
    Mat vp{1}, sunVP{1};
    Map<Mesh> meshes;
    QOpenGLShaderProgram shader, floorShader, depthShader;
    Mesh ghost, furnishings, heldBlock;
    Id heldMaterial = 0;
    Tag shownEntities;
    GLuint detailAtlas = 0;
    bool night = false, detailLabels = false;
    QStringList previewWarnings;
    void clientPreview();
    QString previewNotes() const;
    bool clean = false;
    void preview();
    void upload();
    QImage renderImage();
    GLuint atlas = 0, shadowMap = 0, shadowFbo = 0, emptyVao = 0;
    int uploaded = 0, assetGeneration = -1;
    bool rebuild = true, lightDirty = true;
    std::function<void()> changed, hoverChanged, planeChanged, freeCamChanged, speedChanged;
    std::function<void(Id)> picked;
    std::function<void(Id, bool)> playImpact;
    std::function<void(int, Pos)> inspectDetail;
    int pickedObject(QPoint screen);
    int movingDetail = -1;
    QPoint detailPress;
    Pos detailDelta{};
    bool detailVertical = false;
    Box detailPreview;
    std::optional<Pos> detailSupport;
    QString detailIssue;
    void showFootprint(const Tag *object);
    void dragDetail(QPoint screen);
    void releaseDetail(QPoint screen);
    std::function<void(QString)> message;
    QPointF lastMouse;
    QPoint cursorPos{-1, -1};
    Hit hit;
    Map<Id> brushPreview, lastStamp;
    bool singleBrush() const { return tool >= Tool::Build && tool <= Tool::Paint && !radius; }
    int axisHover = -1;
    QElapsedTimer confirmation, lastImpact;
    QTimer fade;
    Box confirmed;
    bool removed = false;
    QPoint confirmedAt{-1, -1};
    float previewStrength() const;
    void confirmPlacement(Box cells, bool erase);
    void outlineModel(QPainter &, Pos cell, Id id, QColor color, float fill = 0);
    void outlineFace(QPainter &, BlockBox box, Pos normal, QColor color);
    void cursorLabel(QPainter &, QString text, QColor color);
    Pos focus{}, start{}, prev{}, planeNormal{};
    V3 strokeContact{};
    std::optional<V3> strokeHeading;
    bool strokeGap = false, throughPlane = false, sampling = false, eraseAnchor = false;
    Id brushId = 0, mergeSource = 0;
    Id strokeMaterial = 0;
    QString placementIssue, skipped;
    void planBrush(Pos p);
    void writeBrushCell(Pos p, Id id);
    std::optional<Pos> anchor;
    bool pan = false, orbit = false, space = false, over = false, erasing = false;
    bool alternateTool = false;
    bool alternateAction(Qt::KeyboardModifiers modifiers) const {
        return freeCam ? alternateTool : modifiers.testFlag(Qt::ShiftModifier);
    }
    bool freeCam = true;
    // Each gesture ends only when its initiating button is released.
    Qt::MouseButton dragging = Qt::NoButton, navigationButton = Qt::NoButton;
    QSet<int> held, ignoreRepeats;
    QTimer fly;
    QElapsedTimer flightClock;
    View(World &world, Assets &a);
    ~View() override;
    void initializeGL() override;
    void paintGL() override;
    void paintOverlay(QPainter &);
    void clearMesh(Mesh &);
    void makeMesh(Pos key);
    void storeMesh(Mesh &mesh, const std::vector<Vertex> &vertices, int opaque);
    void makeFurnishings();
    void updateMeshes();
    void scene(bool shadow);
    void setFreeCam(bool enabled);
    void stopNavigation(bool stopFlight = true);
    bool flightKey(const QKeyEvent *e) const;
    void turnMouse(QPointF delta);
    void turn(float heading, float tilt, bool inPlace);
    void advanceFlight(float seconds);
    void cameraAxes();
    void camera();
    void fit(bool reset = true);
    void initialView();
    void angle(float heading, float tilt);
    int depth() const { return planeOrigin[planeAxis]; }
    Box planeBox() const;
    void setPlane(int axis, bool align = false);
    void setDepth(int value);
    void resetPlanes();
    void updatePlane();
    void reset() {
        confirmation.invalidate();
        fade.stop();
        rebuild = true;
        lightDirty = true;
        anchor.reset();
        over = false;
        initialView();
    }
    void setTool(Tool t);
    void layer(int y, bool clip);
    Hit trace(QPoint screen, bool plane = false);
    void locate(QPoint p, bool plane = false) { aimTool(p, plane ? Qt::ControlModifier : Qt::NoModifier); }
    void aimTool(QPoint p, Qt::KeyboardModifiers modifiers, Qt::MouseButton button = Qt::NoButton);
    void refreshHover(Qt::KeyboardModifiers modifiers = QApplication::keyboardModifiers());
    void moveTool(QPoint p, Qt::KeyboardModifiers modifiers);
    void applyBrush(Pos p, std::optional<Pos> previous = {});
    Box previewBox() const;
    void finishShape();
    std::function<void()> commitEdit;
    void finishEdit();
    void finishStroke();
    void modify(Pos p, Id id, bool paintOnly = false);
    void mousePressEvent(QMouseEvent *) override;
    void mouseMoveEvent(QMouseEvent *) override;
    void mouseReleaseEvent(QMouseEvent *) override;
    void wheelEvent(QWheelEvent *) override;
    void keyPressEvent(QKeyEvent *) override;
    void keyReleaseEvent(QKeyEvent *) override;
    void leaveEvent(QEvent *) override;
    void focusOutEvent(QFocusEvent *) override;
    void cancel();
};
