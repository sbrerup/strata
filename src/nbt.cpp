#include "nbt.h"
#include <zlib.h>
#include <QtEndian>

namespace {
constexpr qsizetype maxBytes = 512 * 1024 * 1024;
constexpr int maxTags = 4000000, maxDepth = 100;
} // namespace

QByteArray gzipData(const QByteArray &data, bool compress) {
    if (data.size() > maxBytes)
        fail("Input exceeds 512 MiB");
    z_stream z{};
    z.next_in = (Bytef *)data.data();
    z.avail_in = data.size();
    if ((compress ? deflateInit2(&z, 5, Z_DEFLATED, 31, 8, Z_DEFAULT_STRATEGY) : inflateInit2(&z, 47)) !=
        Z_OK)
        fail("Could not start compression");
    auto cleanup = qScopeGuard([&] {
        if (compress)
            deflateEnd(&z);
        else
            inflateEnd(&z);
    });
    QByteArray out;
    int result = Z_OK;
    while (result == Z_OK) {
        if (out.size() >= maxBytes)
            fail("Compression output exceeds 512 MiB");
        qsizetype start = out.size();
        out.resize(start + 65536);
        z.next_out = (Bytef *)out.data() + start;
        z.avail_out = 65536;
        result = compress ? deflate(&z, Z_FINISH) : inflate(&z, Z_NO_FLUSH);
        out.resize(start + 65536 - z.avail_out);
    }
    if (result != Z_STREAM_END)
        fail("Damaged or incomplete compressed file");
    return out;
}

namespace {
// Java DataInput uses modified UTF-8. Each UTF-16 code unit is encoded independently.
QByteArray modified(const QString &s) {
    QByteArray out;
    for (QChar c : s) {
        ushort n = c.unicode();
        if (n && n <= 127)
            out += char(n);
        else {
            if (n > 2047) {
                out += char(224 | (n >> 12));
                out += char(128 | ((n >> 6) & 63));
            } else
                out += char(192 | (n >> 6));
            out += char(128 | (n & 63));
        }
    }
    return out;
}
struct Writer {
    QByteArray buf;
    int tags = 0;
    // Enforce the loader's limits while writing. A highly compressible project
    // can otherwise replace a valid project with one the reader cannot open.
    void append(const char *data, qsizetype len) {
        if (len > maxBytes - buf.size())
            fail("Uncompressed NBT exceeds 512 MiB");
        buf.append(data, len);
    }
    template <class T> void put(T v) {
        T b = qToBigEndian(v);
        append(reinterpret_cast<const char *>(&b), sizeof(T));
    }
    void string(const QString &s) {
        auto bytes = modified(s);
        if (bytes.size() > 65535)
            fail("NBT string too long");
        put<quint16>(bytes.size());
        append(bytes.constData(), bytes.size());
    }
    void write(const Tag &t, int depth = 0) {
        if (++tags > maxTags || depth > maxDepth)
            fail("NBT exceeds complexity limit");
        switch (t.type) {
        case 1:
            put<qint8>(t.num);
            break;
        case 2:
            put<qint16>(t.num);
            break;
        case 3:
        case 5:
            put<qint32>(t.num);
            break;
        case 4:
        case 6:
            put<qint64>(t.num);
            break;
        case 7:
        case 11:
            if (t.type == 11 && t.bytes.size() % 4 != 0)
                fail("Invalid integer array length");
            put<qint32>(t.bytes.size() / (t.type == 7 ? 1 : 4));
            append(t.bytes.constData(), t.bytes.size());
            break;
        case 8:
            string(t.str);
            break;
        case 9:
            if (t.list.size() > size_t(maxTags - tags))
                fail("NBT exceeds complexity limit");
            put<qint8>(t.element);
            put<qint32>(t.list.size());
            for (auto &child : t.list) {
                if (t.element != child.type)
                    fail("Mixed NBT list");
                write(child, depth + 1);
            }
            break;
        case 10:
            for (auto &[key, v] : t.fields) {
                put<qint8>(v.type);
                string(key);
                write(v, depth + 1);
            }
            put<qint8>(0);
            break;
        case 12:
            if (t.longs.size() > size_t(maxBytes - buf.size()) / sizeof(quint64))
                fail("Uncompressed NBT exceeds 512 MiB");
            put<qint32>(t.longs.size());
            for (auto v : t.longs)
                put(v);
            break;
        default:
            fail("Invalid tag type");
        }
    }
};
struct Reader {
    const char *p;
    const char *end;
    int tags = 0;
    const char *take(qsizetype len) {
        if (len < 0 || len > end - p)
            fail("Unexpected end of NBT data");
        const char *s = p;
        p += len;
        return s;
    }
    template <class T> T get() { return qFromBigEndian<T>(take(sizeof(T))); }
    qsizetype length() {
        int n = get<qint32>();
        if (n < 0)
            fail("Invalid array length");
        return n;
    }
    QString string() {
        int len = get<quint16>();
        auto s = (const uchar *)take(len);
        QString out;
        for (int i = 0; i < len;) {
            int c = s[i++];
            if (c < 128)
                out += QChar(c);
            else if (c >= 192 && c < 240) {
                int n = c < 224 ? 1 : 2;
                c &= n == 1 ? 31 : 15;
                while (n--) {
                    if (i >= len || (s[i] & 192) != 128)
                        fail("Invalid NBT text");
                    c = c * 64 + (s[i++] & 63);
                }
                out += QChar(c);
            } else
                return QString::fromUtf8((const char *)s, len);
        }
        return out;
    }
    Tag read(int type, int depth) {
        if (++tags > maxTags || depth > maxDepth)
            fail("NBT exceeds complexity limit");
        Tag t = Tag::scalar(type);
        switch (type) {
        case 1:
            t.num = get<qint8>();
            break;
        case 2:
            t.num = get<qint16>();
            break;
        case 3:
        case 5:
            t.num = get<qint32>();
            break;
        case 4:
        case 6:
            t.num = get<qint64>();
            break;
        case 7:
        case 11: {
            auto n = length() * (type == 7 ? 1 : 4);
            t.bytes = QByteArray(take(n), n);
            break;
        }
        case 8:
            t.str = string();
            break;
        case 9: {
            t.element = get<quint8>();
            auto n = length();
            if (n > maxTags - tags || n > end - p)
                fail("Invalid list length");
            for (int i = 0; i < n; ++i)
                t.list.push_back(read(t.element, depth + 1));
            break;
        }
        case 10:
            while (int id = get<quint8>()) {
                auto k = string();
                t.fields[k] = read(id, depth + 1);
            }
            break;
        case 12: {
            auto n = length();
            if (n > (end - p) / 8)
                fail("Invalid long array size");
            t.longs.resize(n);
            for (auto &x : t.longs)
                x = get<quint64>();
            break;
        }
        default:
            fail("Unknown NBT tag");
        }
        return t;
    }
};
} // namespace
Tag decode(const QByteArray &b) {
    if (b.size() > maxBytes)
        fail("Uncompressed NBT exceeds 512 MiB");
    Reader r{b.data(), b.data() + b.size()};
    if (r.get<quint8>() != 10)
        fail("Expected an NBT compound");
    r.string();
    return r.read(10, 0);
}
QByteArray encode(const Tag &root) {
    Writer w;
    w.put<quint8>(10);
    w.string({});
    w.write(root);
    return w.buf;
}
