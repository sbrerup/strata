#pragma once
#include <QtCore>
#include <map>
#include <vector>

[[noreturn]] inline void fail(const QString &s) {
    throw std::runtime_error(s.toStdString());
}
struct Tag {
    int type = 10, element = 10;
    qint64 num = 0;
    QString str;
    QByteArray bytes;
    std::vector<quint64> longs;
    std::vector<Tag> list;
    std::map<QString, Tag> fields;
    bool operator==(const Tag &) const = default;
    Tag() = default;
    Tag(int i) : type(3), num(i) {}
    Tag(QString s) : type(8), str(std::move(s)) {}
    static Tag scalar(int type, qint64 n = 0) {
        Tag t;
        t.type = type;
        t.num = n;
        return t;
    }
    static Tag array(int element = 10) {
        Tag t = scalar(9);
        t.element = element;
        return t;
    }
    static Tag real(float f) { return scalar(5, std::bit_cast<qint32>(f)); }
    static Tag dbl(double d) { return scalar(6, std::bit_cast<qint64>(d)); }
    double asDouble() const { return std::bit_cast<double>(num); }
    Tag &operator[](const QString &k) { return fields[k]; }
    const Tag &at(const QString &k) const {
        static const Tag empty = scalar(0);
        auto it = fields.find(k);
        return it == fields.end() ? empty : it->second;
    }
    int value(const QString &k, int def = 0) const { return at(k).type ? int(at(k).num) : def; }
    QString text(const QString &k) const { return at(k).str; }
};
QByteArray encode(const Tag &root);
Tag decode(const QByteArray &buffer);
QByteArray gzipData(const QByteArray &data, bool compress);
