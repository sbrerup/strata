#include "detailpanel.h"
#include "view.h"
#include "blocklight.h"
#include "editor.h"
#include "furnishings.h"
#include "shaders.h"
#include <glm/gtc/matrix_transform.hpp>
#include <glm/gtc/type_ptr.hpp>
#include <cmath>
namespace {
constexpr int resolution = 3072;
using lighting::sun;
bool visible(const Mat &m, Pos k) {
    auto c = m * glm::vec4(V3(k * 16 + 8), 1);
    auto h = (glm::abs(m[0]) + glm::abs(m[1]) + glm::abs(m[2])) * 9.f;
    return glm::all(glm::lessThanEqual(glm::abs(V3(c)), V3(h) + c.w + h.w));
}
void program(QOpenGLShaderProgram &s, QByteArray v, QByteArray f) {
    if (!s.addShaderFromSourceCode(QOpenGLShader::Vertex, v) ||
        !s.addShaderFromSourceCode(QOpenGLShader::Fragment, f) || !s.link())
        fail(s.log());
}
} // namespace
View::View(World &world, Assets &a) : w(world), assets(a) {
    setFocusPolicy(Qt::StrongFocus);
    setMouseTracking(true);
    fade.setInterval(16);
    connect(&fade, &QTimer::timeout, this, [this] {
        if (confirmation.elapsed() >= 165) {
            confirmation.invalidate();
            fade.stop();
        }
        update();
    });
    fly.setInterval(16);
    connect(&fly, &QTimer::timeout, this, [this] {
        // Avoid jumping across the build after a slow frame.
        advanceFlight(std::min(flightClock.restart(), 100LL) * .001f);
    });
}
void View::initializeGL() {
    initializeOpenGLFunctions();
    program(shader, shaders::vertex, shaders::fragment);
    program(depthShader, shaders::vertex, shaders::depth);
    program(floorShader, shaders::quad, shaders::floor);
    glGenVertexArrays(1, &emptyVao);
    glGenTextures(1, &detailAtlas);
    glGenTextures(1, &atlas);
    glBindTexture(GL_TEXTURE_2D_ARRAY, atlas);
    glTexImage3D(GL_TEXTURE_2D_ARRAY, 0, GL_RGBA8, Assets::tileSize, Assets::tileSize, Assets::capacity, 0,
                 GL_RGBA, GL_UNSIGNED_BYTE, nullptr);
    glTexParameteri(GL_TEXTURE_2D_ARRAY, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
    glTexParameteri(GL_TEXTURE_2D_ARRAY, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_LINEAR);
    glTexParameteri(GL_TEXTURE_2D_ARRAY, GL_TEXTURE_MAX_LEVEL, 4);
    glGenTextures(1, &shadowMap);
    glBindTexture(GL_TEXTURE_2D, shadowMap);
    glTexImage2D(GL_TEXTURE_2D, 0, GL_DEPTH_COMPONENT24, resolution, resolution, 0, GL_DEPTH_COMPONENT,
                 GL_FLOAT, nullptr);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_COMPARE_MODE, GL_COMPARE_REF_TO_TEXTURE);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_COMPARE_FUNC, GL_LEQUAL);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
    glGenFramebuffers(1, &shadowFbo);
    glBindFramebuffer(GL_FRAMEBUFFER, shadowFbo);
    glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, shadowMap, 0);
    glDrawBuffer(GL_NONE);
    glReadBuffer(GL_NONE);
    glBindFramebuffer(GL_FRAMEBUFFER, defaultFramebufferObject());
}
void View::clearMesh(Mesh &m) {
    if (m.vao)
        glDeleteVertexArrays(1, &m.vao);
    if (m.vbo)
        glDeleteBuffers(1, &m.vbo);
    m = {};
}
View::~View() {
    if (!context() || !isValid())
        return;
    makeCurrent();
    for (auto &[_, m] : meshes)
        clearMesh(m);
    clearMesh(ghost);
    clearMesh(heldBlock);
    glDeleteVertexArrays(1, &emptyVao);
    clearMesh(furnishings);
    glDeleteTextures(1, &detailAtlas);
    glDeleteTextures(1, &atlas);
    glDeleteTextures(1, &shadowMap);
    glDeleteFramebuffers(1, &shadowFbo);
    doneCurrent();
}
void View::makeMesh(Pos key) {
    auto it = w.chunks.find(key);
    bool context = survey && showTerrain && survey->terrain.chunks.contains(key);
    if ((it == w.chunks.end() && !context) || (cut && key.y * 16 > planeOrigin.y)) {
        if (auto old = meshes.find(key); old != meshes.end()) {
            clearMesh(old->second);
            meshes.erase(old);
        }
        return;
    }
    auto &mesh = meshes[key];
    mesh.lamps.clear();
    auto chunk = it == w.chunks.end() ? nullptr : it->second.get();
    std::vector<Vertex> opaque, trans;
    auto read = [&](Pos p) -> Id {
        if (cut && p.y > planeOrigin.y)
            return 0;
        return section(p) == key && !context && chunk ? chunk->cells[offset(p)] : visibleBlock(p);
    };
    for (int index = 0; index < 4096; index++) {
        Pos p = key * 16 + local(index);
        Id id = read(p);
        if (!id)
            continue;
        auto &m = assets.get(id);
        if (m.emission && mesh.lamps.size() < 32)
            mesh.lamps.emplace_back(p.x + .5f, p.y + .5f, p.z + .5f, m.emission);
        auto &v = m.glass ? trans : opaque;
        lighting::faces(
            assets, p, id, m, context && !w.get(p), read, [](const Face &) { return true; },
            [&](const Face &f, glm::vec4 shades) {
                for (int j : {0, 1, 2, 2, 3, 0})
                    v.push_back(
                        {V3(p) + f.p[j], V3(f.uv[j], f.texture), V2(shades[j], m.bright ? 0.f : .84f)});
            });
    }
    int count = opaque.size();
    opaque.insert(opaque.end(), trans.begin(), trans.end());
    storeMesh(mesh, opaque, count);
}
void View::storeMesh(Mesh &mesh, const std::vector<Vertex> &vertices, int opaque) {
    mesh.opaque = opaque;
    mesh.total = vertices.size();
    if (!mesh.total)
        return;
    if (!mesh.vao) {
        glGenVertexArrays(1, &mesh.vao);
        glGenBuffers(1, &mesh.vbo);
        glBindVertexArray(mesh.vao);
        glBindBuffer(GL_ARRAY_BUFFER, mesh.vbo);
        for (int i = 0; i < 3; i++) {
            glEnableVertexAttribArray(i);
            glVertexAttribPointer(i, i == 2 ? 2 : 3, GL_FLOAT, GL_FALSE, sizeof(Vertex),
                                  (void *)(i * sizeof(V3)));
        }
    }
    glBindBuffer(GL_ARRAY_BUFFER, mesh.vbo);
    glBufferData(GL_ARRAY_BUFFER, vertices.size() * sizeof(Vertex), vertices.data(),
                 &mesh == &ghost ? GL_STREAM_DRAW : GL_STATIC_DRAW);
}
void View::makeFurnishings() {
    auto scene = buildFurnishings(*this);
    previewWarnings = std::move(scene.warnings);
    std::vector<Vertex> opaque, trans;
    for (const auto &[face, bright, blend] : scene.surfaces) {
        auto &buffer = blend ? trans : opaque;
        float shade = lighting::detail(face, bright);
        for (int i : {0, 1, 2, 2, 3, 0})
            buffer.push_back({face.p[i], V3(face.uv[i], face.texture), V2(shade, bright ? 0.f : .78f)});
    }
    int count = opaque.size();
    opaque.insert(opaque.end(), trans.begin(), trans.end());
    storeMesh(furnishings, opaque, count);
    glActiveTexture(GL_TEXTURE2);
    glBindTexture(GL_TEXTURE_2D_ARRAY, detailAtlas);
    glTexImage3D(GL_TEXTURE_2D_ARRAY, 0, GL_RGBA8, Furnishings::width, Furnishings::height,
                 std::max<int>(1, scene.decals.size()), 0, GL_RGBA, GL_UNSIGNED_BYTE, nullptr);
    glTexParameteri(GL_TEXTURE_2D_ARRAY, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
    glTexParameteri(GL_TEXTURE_2D_ARRAY, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
    glTexParameteri(GL_TEXTURE_2D_ARRAY, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
    glTexParameteri(GL_TEXTURE_2D_ARRAY, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
    for (int i = 0; i < int(scene.decals.size()); ++i)
        glTexSubImage3D(GL_TEXTURE_2D_ARRAY, 0, 0, 0, i, Furnishings::width, Furnishings::height, 1, GL_RGBA,
                        GL_UNSIGNED_BYTE, scene.decals[i].constBits());
    shownEntities = w.entities;
}
void View::updateMeshes() {
    if (assetGeneration != assets.generation) {
        uploaded = 0;
        assetGeneration = assets.generation;
        heldMaterial = 0;
        rebuild = true;
    }
    if (rebuild) {
        for (auto &[_, m] : meshes)
            clearMesh(m);
        meshes.clear();
        for (auto &[key, c] : w.chunks)
            makeMesh(key);
        if (survey && showTerrain)
            for (auto &[key, c] : survey->terrain.chunks)
                if (!w.chunks.contains(key))
                    makeMesh(key);
    } else
        for (auto k : w.dirty)
            makeMesh(k);
    if (rebuild || !w.dirty.empty() || shownEntities != w.entities) {
        makeFurnishings();
        lightDirty = true;
    }
    rebuild = false;
    w.dirty.clear();
    upload();
}
void View::upload() {
    glActiveTexture(GL_TEXTURE0);
    glBindTexture(GL_TEXTURE_2D_ARRAY, atlas);
    if (uploaded < int(assets.textures.size())) {
        for (; uploaded < int(assets.textures.size()); uploaded++)
            glTexSubImage3D(GL_TEXTURE_2D_ARRAY, 0, 0, 0, uploaded, Assets::tileSize, Assets::tileSize, 1,
                            GL_RGBA, GL_UNSIGNED_BYTE, assets.textures[uploaded].constBits());
        glGenerateMipmap(GL_TEXTURE_2D_ARRAY);
    }
}
void View::cameraAxes() {
    // At the exact top view the forward vector is parallel to Y. Use yaw to keep a stable right axis.
    auto snap = [](float n) { return std::abs(n) < 1e-6f ? 0.f : n; };
    right = V3(snap(cos(yaw)), 0, -snap(sin(yaw)));
    forward = V3(right.z * snap(cos(pitch)), -snap(sin(pitch)), -right.x * snap(cos(pitch)));
    up = glm::cross(right, forward);
}
void View::turnMouse(QPointF delta) {
    // At 100% each mode keeps its original radians per logical pixel.
    const bool look =
        freeCam && (navigationButton == Qt::RightButton || navigationButton == Qt::MiddleButton);
    const float rate = (play ? .0028f : look ? .0035f : .008f) * (mouseSensitivity / 100.f);
    turn(-delta.x() * rate, delta.y() * rate, look);
}
void View::turn(float heading, float tilt, bool inPlace) {
    auto oldForward = forward;
    yaw += heading;
    pitch = std::clamp(pitch + tilt, -1.5707f, 1.5707f);
    cameraAxes();
    // Keep the eye fixed while looking around, and the target fixed while orbiting.
    if (inPlace)
        target += (forward - oldForward) * distance;
}
void View::advanceFlight(float seconds) {
    cameraAxes();
    auto pressed = [this](int key) { return int(held.contains(key)); };
    int x = pressed(Qt::Key_Right) - pressed(Qt::Key_Left);
    int z = pressed(Qt::Key_Up) - pressed(Qt::Key_Down);
    if (freeCam && QApplication::keyboardModifiers().testFlag(Qt::ControlModifier) && (x || z)) {
        turn(-x * seconds * 1.5f, -z * seconds * 1.5f, true);
        x = z = 0;
    }
    x += pressed(Qt::Key_D) - pressed(Qt::Key_A);
    z += pressed(Qt::Key_W) - pressed(Qt::Key_S);
    // Keep WASD level in Free cam, even when looking straight up or down.
    auto ahead = freeCam ? V3(right.z, 0, -right.x) : forward;
    auto move = ahead * float(z) + right * float(x);
    move.y += pressed(Qt::Key_E) - pressed(Qt::Key_Q) + pressed(Qt::Key_PageUp) - pressed(Qt::Key_PageDown) +
              pressed(Qt::Key_Space) - pressed(Qt::Key_Shift);
    if (freeCam) {
        target += move / std::max(1.f, glm::length(move)) * (flightSpeed * seconds);
        // Flight moves the block under a stationary cursor, including during a brush stroke.
        if (!orbit && !pan && rect().contains(cursorPos))
            moveTool(cursorPos, QApplication::keyboardModifiers());
    } else
        target += move * (std::max(3.f, distance) * .009f * seconds / .016f);
    update();
}
void View::camera() {
    cameraAxes();
    float aspect = float(width()) / std::max(1, height());
    float h = distance * halfSpan();
    float back = ortho ? distance * 4 : distance;
    if (ortho && std::abs(forward[planeAxis]) == 1.f)
        back += std::max(0.f, (target[planeAxis] - depth()) * forward[planeAxis]);
    eye = target - forward * back;
    float nearPlane = freeCam ? .025f : std::max(.025f, distance * .001f);
    float y = nearPlane * halfSpan();
    Mat proj = ortho ? glm::ortho(-h * aspect, h * aspect, -h, h, .01f, distance * 12 + 1000)
                     : glm::frustum(-y * aspect, y * aspect, -y, y, nearPlane, distance * 12 + 3000);
    vp = proj * glm::lookAt(eye, target, up);
}
void View::initialView() {
    fit();
    if (!freeCam || w.selection || !visibleBounds().valid())
        return;
    // Approach a visible surface from outside the build. Keep the overview
    // for sparse projects where the center ray falls through a gap.
    auto surface = trace(rect().center());
    constexpr float approach = 20.f;
    if (surface.found && glm::dot(surface.point - eye, forward) > approach) {
        target = surface.point;
        distance = approach;
        refreshHover();
        update();
    }
}
void View::fit(bool reset) {
    if (reset) {
        yaw = .57f;
        pitch = .47f;
    }
    Box area = w.selection.value_or(visibleBounds());
    if (!area.valid()) {
        target = V3(planeOrigin);
        distance = freeCam ? 5.f : 37.f;
        if (freeCam) {
            target += V3(.5f);
            target[planeAxis] = depth();
        }
        if (reset)
            pitch = freeCam ? std::asin(1.62f / distance) : .67f;
        refreshHover();
        update();
        return;
    }
    target = (V3(area.lo) + V3(area.hi) + 1.f) * .5f;
    camera();
    float aspect = float(width()) / std::max(1, height());
    // Find a camera target that fits the projected silhouette between the toolbars.
    // The perspective depth offset at either extreme is independent of distance.
    const float span = halfSpan();
    float top = span * std::clamp(1.f - 148.f / std::max(1, height()), .52f, .82f),
          bottom = span * std::clamp(1.f - 2.f * (std::min(66, height() / 12) + 38.f) / height(), .60f, .80f);
    float side = span * aspect * .86f;
    float leftEdge = -1e10f, rightEdge = 1e10f, topEdge = -1e10f, bottomEdge = 1e10f, front = 0;
    auto test = [&](V3 p) {
        auto v = p - target;
        float z = ortho ? 0 : -glm::dot(v, forward);
        float x = glm::dot(v, right), y = glm::dot(v, up);
        leftEdge = std::max(leftEdge, x + z * side);
        rightEdge = std::min(rightEdge, x - z * side);
        topEdge = std::max(topEdge, y + z * top);
        bottomEdge = std::min(bottomEdge, y - z * bottom);
        front = std::max(front, z);
    };
    if (w.count && w.count < 1500000 && !w.selection && !survey && w.intent.empty() &&
        w.entities.list.empty())
        w.visit(area, [&](Pos p, Id) { test(V3(p) + .5f); });
    else
        for (int i = 0; i < 8; i++)
            test(V3(area.lo) + V3(area.size()) * V3(i & 1, (i >> 1) & 1, (i >> 2) & 1));
    // Keep a small build within arm's reach. A narrower lens needs more room
    // around the edge cells because their centers define the silhouette.
    float padding = freeCam ? std::max(2.f, 1.f / span) : 3.f;
    distance = std::max({freeCam ? 3.f : 5.f, front, (leftEdge - rightEdge) / (2 * side),
                         (topEdge - bottomEdge) / (top + bottom)}) +
               padding;
    target += right * ((leftEdge + rightEdge) * .5f) +
              up * ((topEdge + bottomEdge + (bottom - top) * distance) * .5f);
    refreshHover();
    update();
}
void View::angle(float y, float p) {
    yaw = y;
    pitch = p;
    refreshHover();
    update();
}
void View::scene(bool shadow) {
    auto &program = shadow ? depthShader : shader;
    program.bind();
    glUniformMatrix4fv(program.uniformLocation("vp"), 1, GL_FALSE, glm::value_ptr(shadow ? sunVP : vp));
    program.setUniformValue("atlas", 0);
    glActiveTexture(GL_TEXTURE2);
    glBindTexture(GL_TEXTURE_2D_ARRAY, detailAtlas);
    glActiveTexture(GL_TEXTURE0);
    program.setUniformValue("decals", 2);
    if (!shadow) {
        glUniformMatrix4fv(program.uniformLocation("sun"), 1, GL_FALSE, glm::value_ptr(sunVP));
        program.setUniformValue("previewMode", 0);
        program.setUniformValue("shadowMap", 1);
        program.setUniformValue("lit", shadows && !night);
        program.setUniformValue("night", night);
        if (night) {
            std::vector<QVector4D> lamps;
            for (const auto &[_, mesh] : meshes)
                lamps.insert(lamps.end(), mesh.lamps.begin(), mesh.lamps.end());
            auto distanceToTarget = [&](const QVector4D &light) {
                auto delta = V3(light.x(), light.y(), light.z()) - target;
                return glm::dot(delta, delta);
            };
            int count = std::min<int>(32, lamps.size());
            std::partial_sort(
                lamps.begin(), lamps.begin() + count, lamps.end(),
                [&](const auto &a, const auto &b) { return distanceToTarget(a) < distanceToTarget(b); });
            program.setUniformValue("lampCount", count);
            if (count)
                program.setUniformValueArray("lamps", lamps.data(), count);
        }
    }
    std::vector<std::pair<float, Mesh *>> glass;
    for (auto &[key, m] : meshes) {
        if (!m.total || (!shadow && !visible(vp, key)))
            continue;
        glBindVertexArray(m.vao);
        glDrawArrays(GL_TRIANGLES, 0, m.opaque);
        if (!shadow && m.total > m.opaque)
            glass.emplace_back(glm::dot(forward, V3(key)), &m);
    }
    if (furnishings.total) {
        glBindVertexArray(furnishings.vao);
        glDrawArrays(GL_TRIANGLES, 0, furnishings.opaque);
        if (!shadow && furnishings.total > furnishings.opaque)
            glass.emplace_back(glm::dot(forward, target / 16.f), &furnishings);
    }
    if (!glass.empty()) {
        glEnable(GL_BLEND);
        glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
        std::sort(glass.rbegin(), glass.rend());
        for (auto &[_, m] : glass) {
            glBindVertexArray(m->vao);
            glDrawArrays(GL_TRIANGLES, m->opaque, m->total - m->opaque);
        }
        glDisable(GL_BLEND);
    }
    program.release();
}
void View::paintGL() {
    camera();
    updateMeshes();
    glDisable(GL_SCISSOR_TEST);
    glEnable(GL_DEPTH_TEST);
    glDepthMask(GL_TRUE);
    glDepthFunc(GL_LEQUAL);
    glDisable(GL_BLEND);
    glDisable(GL_CULL_FACE);
    if (lightDirty && shadows) {
        Box b = visibleBounds();
        if (!b.valid())
            b = Box(Pos(-1), Pos(1));
        V3 c = (V3(b.lo) + V3(b.hi) + 1.f) * .5f;
        float s = .65f * glm::length(V3(b.size())) + 4;
        sunVP = glm::ortho(-s, s, -s, s, .1f, 4 * s) * glm::lookAt(c + sun * 2.f * s, c, V3(0, 1, 0));
        glBindFramebuffer(GL_FRAMEBUFFER, shadowFbo);
        glViewport(0, 0, resolution, resolution);
        glClear(GL_DEPTH_BUFFER_BIT);
        glEnable(GL_POLYGON_OFFSET_FILL);
        glPolygonOffset(1.6f, 2.f);
        scene(true);
        glDisable(GL_POLYGON_OFFSET_FILL);
        glBindFramebuffer(GL_FRAMEBUFFER, defaultFramebufferObject());
        lightDirty = false;
    }
    glActiveTexture(GL_TEXTURE1);
    glBindTexture(GL_TEXTURE_2D, shadowMap);
    glActiveTexture(GL_TEXTURE0);
    glViewport(0, 0, width() * devicePixelRatioF(), height() * devicePixelRatioF());
    glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
    glDisable(GL_DEPTH_TEST);
    floorShader.bind();
    glUniformMatrix4fv(floorShader.uniformLocation("sun"), 1, GL_FALSE, glm::value_ptr(sunVP));
    floorShader.setUniformValue("playing", bool(play));
    floorShader.setUniformValue("planeAxis", play ? 1 : planeAxis);
    floorShader.setUniformValue("planeDepth", float(play ? play->player.floorY.value_or(0) : depth()));
    floorShader.setUniformValue("mirrorX", !clean && mirrorsTool() && mirrorX);
    floorShader.setUniformValue("mirrorZ", !clean && mirrorsTool() && mirrorZ);
    floorShader.setUniformValue("mirror", (mirrorTwice.x + 1) * .5f, (mirrorTwice.z + 1) * .5f);
    floorShader.setUniformValue("ortho", ortho);
    floorShader.setUniformValue("eye", eye.x, eye.y, eye.z);
    floorShader.setUniformValue("forward", forward.x, forward.y, forward.z);
    floorShader.setUniformValue("right", right.x, right.y, right.z);
    floorShader.setUniformValue("up", up.x, up.y, up.z);
    floorShader.setUniformValue("aspect", float(width()) / std::max(1, height()));
    floorShader.setUniformValue("halfSpan", halfSpan());
    // A Free cam pivot follows the eye even when flying away from the workplane.
    // Fade the grid relative to the camera's height above that plane instead.
    auto center = freeCam ? eye : target;
    float planeDistance = std::abs(eye[planeAxis] - depth());
    float gridRange = freeCam ? std::max(32.f, 5.f * planeDistance) : distance;
    float gridSpacing = 1.f;
    while ((freeCam ? planeDistance : distance) >= 95.f * gridSpacing)
        gridSpacing *= 4.f;
    floorShader.setUniformValue("center", center.x, center.y, center.z);
    floorShader.setUniformValue("gridRange", gridRange);
    floorShader.setUniformValue("gridSpacing", gridSpacing);
    floorShader.setUniformValue("scale", distance);
    floorShader.setUniformValue("shadowMap", 1);
    bool showGrid = play ? play->player.floorY.has_value() : grid && !clean;
    floorShader.setUniformValue("lit", shadows && !night && showGrid);
    floorShader.setUniformValue("night", night);
    floorShader.setUniformValue("grid", showGrid);
    glBindVertexArray(emptyVao);
    glDrawArrays(GL_TRIANGLES, 0, 3);
    floorShader.release();
    glEnable(GL_DEPTH_TEST);
    scene(false);
    if (!clean) {
        if (play && !play->chips.empty())
            drawChips();
        preview();
        if (play)
            drawHeldBlock();
    }
    glBindVertexArray(0);
    glDisable(GL_DEPTH_TEST);
    if (clean)
        return;
    QPainter p(this);
    if (play)
        play->paint(p);
    else {
        drawDetails(p, *this);
        paintOverlay(p);
    }
}

void View::drawHeldBlock() {
    // Draw the equipped model in its own depth range, sharing the viewport's atlas.
    if (heldMaterial != selected) {
        std::vector<Vertex> vertices;
        for (const auto &face : assets.itemFaces(selected)) {
            float shade = .8f + .3f * glm::dot(face.normal, sun);
            for (int i : {0, 1, 2, 2, 3, 0})
                vertices.push_back({face.p[i] - .5f, V3(face.uv[i], face.texture), V2(shade, 0)});
        }
        storeMesh(heldBlock, vertices, vertices.size());
        heldMaterial = selected;
        upload();
    }
    if (!heldBlock.total)
        return;
    float swing = sinf((1.f - play->swing) * 3.14159f) * (.7f + .6f * play->swing);
    float size = std::min(height() * .187f, width() * .115f);
    Mat m = glm::ortho(0.f, float(width()), 0.f, float(height()), -2.f, 2.f);
    // Keep at least two faces lit and visible throughout the stroke. Walking
    // moves the held model by a few pixels without displacing the crosshair.
    float x = .88f + .35f * swing + .046f * play->sway * sinf(play->stride);
    float y = .85f + .195f * swing + .035f * play->sway * sinf(2 * play->stride);
    m = glm::translate(m, V3(width() - size * x, size * y, 0));
    m = glm::scale(m, V3(size, size, 1));
    m = glm::rotate(m, -.11f * swing, V3(0, 0, 1));
    m = glm::rotate(m, .34f + swing * .15f, V3(1, 0, 0));
    m = glm::rotate(m, -.59f + swing * .2f, V3(0, 1, 0));
    shader.bind();
    glUniformMatrix4fv(shader.uniformLocation("vp"), 1, GL_FALSE, glm::value_ptr(m));
    shader.setUniformValue("lit", false);
    shader.setUniformValue("previewMode", 0);
    glClear(GL_DEPTH_BUFFER_BIT);
    glEnable(GL_BLEND);
    glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
    glBindVertexArray(heldBlock.vao);
    glDrawArrays(GL_TRIANGLES, 0, heldBlock.total);
    glDisable(GL_BLEND);
    shader.release();
}

QImage View::renderImage() {
    clean = true;
    auto image = grabFramebuffer();
    clean = false;
    update();
    return image;
}
void View::preview() {
    Box box;
    int copies = 1;
    if (play) {
        if (!play->showingPlacement())
            return;
    } else {
        if (!over || dragging || pan || orbit || space || sampling || !placementIssue.isEmpty() ||
            tool == Tool::Detail || tool == Tool::Hand || tool == Tool::Pick || tool == Tool::Select ||
            tool == Tool::Fill)
            return;
        box = previewBox();
        if (tool == Tool::Paste && cut && box.hi.y > planeOrigin.y)
            return;
        if (mirrorsTool())
            copies = (mirrorX ? 2 : 1) * (mirrorZ ? 2 : 1);
        if (tool != Tool::Paste && box.volume() * copies > 180000)
            return;
        if (tool == Tool::Paste && clipboard.blocks.size() > 95000)
            return;
    }
    const bool remove = !play && (erasing || tool == Tool::Erase);
    Map<Id> reflected;
    std::vector<Vertex> vertices;
    auto addFace = [&](Pos p, const Face &f) {
        float brightness = .72f + .27f * std::max(0.f, glm::dot(f.normal, sun));
        for (int j : {0, 1, 2, 2, 3, 0})
            vertices.push_back(
                {V3(p) + f.p[j] + .003f * f.normal, V3(f.uv[j], f.texture), V2(brightness, 0)});
    };
    auto add = [&](Pos p, Id id) {
        if (!id || vertices.size() >= 900000)
            return;
        auto &m = assets.get(id);
        V3 viewDir = ortho ? -forward : eye - V3(p) - .5f;
        for (auto &f : m.faces) {
            if (glm::dot(viewDir, f.normal) < 0.f)
                continue;
            if (!play && f.cull >= 0) {
                Pos q = p + dirs[f.cull];
                if (tool == Tool::Paste && clipboard.blocks.contains(q - focus))
                    continue;
                if (copies > 1 && reflected.contains(q))
                    continue;
                if (copies == 1 && !remove && (tool == Tool::Box || (!roundBrush && tool == Tool::Build)) &&
                    box.has(q) && (!cut || q.y <= planeOrigin.y))
                    continue;
            }
            addFace(p, f);
        }
    };
    auto previewCell = [&](Pos q, Id id) {
        if (remove)
            id = visibleBlock(q);
        if (!id)
            return;
        if (copies > 1)
            reflected[q] = id;
        else
            add(q, id);
    };
    auto place = [&](Pos p) { brushCells(p, remove ? 0 : brushId, tool == Tool::Paint, previewCell, true); };
    auto solidBrush = [&] {
        const auto &m = assets.get(brushId);
        return m.solid && m.faces.size() == 6 &&
               std::ranges::all_of(m.faces, [](const Face &f) { return f.cull >= 0; });
    };
    if (play)
        for (auto [p, id] : play->preview)
            add(p, id);
    else if (singleBrush())
        for (auto [p, id] : brushPreview)
            add(p, remove ? visibleBlock(p) : id);
    else if (tool == Tool::Build && copies == 1 && !remove && solidBrush()) {
        // A filled cube or sphere has exactly one exposed face at each
        // end of a scanline. Generate just those faces, even at Clip Y.
        vertices.reserve(6 * 6 * (2 * radius + 1) * (2 * radius + 1));
        for (const auto &f : assets.get(brushId).faces) {
            if (ortho && glm::dot(-forward, f.normal) <= 1e-6f)
                continue;
            int axis = f.cull / 2;
            for (int a = -radius; a <= radius; ++a)
                for (int b = -radius; b <= radius; ++b) {
                    int extent = brushHalfSpan(radius, roundBrush, a, b);
                    if (extent < 0)
                        continue;
                    Pos cell = focus + extent * dirs[f.cull];
                    cell[(axis + 1) % 3] += a;
                    cell[(axis + 2) % 3] += b;
                    if (cut && cell.y > planeOrigin.y) {
                        if (axis != 1)
                            continue;
                        cell.y = planeOrigin.y;
                    }
                    if (ortho || glm::dot(eye - V3(cell) - f.p[0], f.normal) > 0)
                        addFace(cell, f);
                }
        }
    } else if (tool == Tool::Paste)
        for (auto &[p, id] : clipboard.blocks)
            add(p + focus, id);
    else if (anchor && tool == Tool::Line)
        line(*anchor, focus, place);
    else if (anchor)
        shape(box, tool, hollow, place, planeAxis);
    else
        shape(box, roundBrush ? Tool::Sphere : Tool::Box, false, place);
    // Merge overlapping reflections before culling internal faces and drawing translucent ghosts.
    for (auto &[p, id] : reflected)
        add(p, id);
    if (vertices.empty())
        return;
    storeMesh(ghost, vertices, vertices.size());
    upload();
    // A workplane stroke intentionally goes through foreground geometry.
    bool xray = !play && throughPlane && singleBrush();
    if (xray)
        glDisable(GL_DEPTH_TEST);
    glBindVertexArray(ghost.vao);
    shader.bind();
    shader.setUniformValue("previewMode", play ? 3 : remove ? 2 : 1);
    shader.setUniformValue("previewOpacity", play ? .8f * play->previewStrength() : previewStrength());
    if (play)
        shader.setUniformValue("reticle", float(width() * devicePixelRatioF() * .5),
                               float(height() * devicePixelRatioF() * .5));
    glEnable(GL_BLEND);
    glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
    glDrawArrays(GL_TRIANGLES, 0, vertices.size());
    if (xray)
        glEnable(GL_DEPTH_TEST);
    glDisable(GL_BLEND);
    shader.release();
}

QString View::previewNotes() const {
    QStringList text;
    auto mode = night ? "Night" : "Day";
    auto source = assets.jar ? "Java " + assets.version : QString("No client JAR · placeholder models");
    auto pack = assets.pack ? QFileInfo(assets.packPath).fileName() : QString("Default resources");
    text << QString("%1 · %2 · %3").arg(mode, source, pack)
         << "Check in Minecraft before delivery. Lighting, special models, pose, glyphs, animation and pack "
            "effects are approximate.";
    if (night)
        text << "Night estimates use up to 32 nearby light sources without wall occlusion.";
    if (assets.full)
        text << "The block atlas filled up. Some textures are missing.";
    text << previewWarnings;
    return text.join('\n');
}

void View::clientPreview() {
    QDialog d(window());
    d.setWindowTitle("Client preview");
    d.setObjectName("clientPreview");
    auto form = new QFormLayout(&d);
    auto time = new QComboBox;
    time->setObjectName("timeOfDay");
    time->addItems({"Day", "Night"});
    time->setCurrentIndex(night);
    form->addRow("Lighting", time);
    auto row = new QHBoxLayout;
    auto name = new QLabel;
    name->setTextFormat(Qt::PlainText);
    auto choose = new QPushButton("Choose ZIP…");
    auto clear = new QPushButton("Use default");
    row->addWidget(name, 1);
    row->addWidget(choose);
    row->addWidget(clear);
    form->addRow("Resource pack", row);
    QString path;
    auto select = [&](const QString &file) {
        path = file;
        name->setText(file.isEmpty()
                          ? "Default"
                          : name->fontMetrics().elidedText(QFileInfo(file).fileName(), Qt::ElideMiddle, 180));
        name->setToolTip(file);
        clear->setEnabled(!file.isEmpty());
    };
    select(assets.packPath);
    connect(choose, &QPushButton::clicked, &d, [&] {
        auto file = QFileDialog::getOpenFileName(&d, "Resource pack",
                                                 path.isEmpty() ? instanceDir() + "/resourcepacks" : path,
                                                 "Resource packs (*.zip)");
        if (!file.isEmpty())
            select(file);
    });
    connect(clear, &QPushButton::clicked, &d, [&] { select({}); });
    auto labels = new QCheckBox("Show object labels in the editor");
    labels->setObjectName("detailLabels");
    labels->setChecked(detailLabels);
    form->addRow(labels);
    auto note =
        new QLabel("The viewport and clean PNG use the same lighting and local assets. "
                   "Revisions record the client version and pack fingerprint. Share the pack separately.\n\n"
                   "Current preview\n" +
                   previewNotes());
    note->setTextFormat(Qt::PlainText);
    note->setWordWrap(true);
    note->setMinimumWidth(440);
    form->addRow(note);
    auto buttons = new QDialogButtonBox(QDialogButtonBox::Apply | QDialogButtonBox::Cancel);
    form->addRow(buttons);
    connect(buttons, &QDialogButtonBox::rejected, &d, &QDialog::reject);
    connect(buttons->button(QDialogButtonBox::Apply), &QAbstractButton::clicked, &d, [&] {
        try {
            if (path != assets.packPath || !path.isEmpty()) {
                assets.setPack(path);
                if (auto editor = dynamic_cast<Editor *>(window())) {
                    editor->use(selected, false);
                    editor->hotbar->viewport()->update();
                }
            }
            night = time->currentIndex() == 1;
            detailLabels = labels->isChecked();
            update();
            d.accept();
        } catch (const std::exception &ex) {
            QMessageBox::warning(&d, "Resource pack", ex.what());
        }
    });
    d.exec();
}
