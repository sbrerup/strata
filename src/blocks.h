#pragma once
#include "world.h"
#include <zip.h>
using V3 = glm::vec3;
using V2 = glm::vec2;
struct BlockBox {
    V3 lo, hi;
};
struct Face {
    V3 p[4];
    V2 uv[4];
    V3 normal;
    int texture = 0, cull = -1;
};
struct Model {
    std::vector<Face> faces;
    std::vector<BlockBox> pickBoxes;
    bool solid = false, glass = false, bright = false;
    int emission = 0;
};
QString pretty(Id id);
QString prism();
QString instanceDir();
struct Assets {
    static constexpr int tileSize = 64, capacity = 2048;
    zip_t *jar = nullptr;
    zip_t *pack = nullptr;
    QString packPath, packHash;
    int generation = 0;
    bool full = false;
    QString version;
    QJsonObject registry;
    QList<Id> catalog;
    std::vector<QImage> textures;
    QHash<QString, int> textureIds;
    QHash<QString, QJsonObject> models;
    std::deque<Model> loaded;
    QHash<Id, QPixmap> icons;
    Assets();
    ~Assets();
    void setPack(const QString &path);
    QByteArray read(QString file);
    QJsonObject json(QString file);
    QJsonObject model(QString key, int depth = 0);
    int texture(QString key, QColor color = Qt::white);
    const Model &get(Id id);
    std::vector<Face> itemFaces(Id id);
    Model make(Id id);
    QPixmap icon(Id id);
    QJsonObject options(Id id) const;
    Props defaults(Id id) const;
};
