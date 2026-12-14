#pragma once
#include <QBuffer>
#include <QCryptographicHash>
#include <QDir>
#include <QFileInfo>
#include <QStandardPaths>
#include <QStorageInfo>
#include <QImageReader>
#include <QJsonArray>
#include <QJsonDocument>
#include <QRegularExpression>
#include <QTemporaryFile>
#include <QUuid>
#include <memory>
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>

namespace LLSharing {
constexpr qint64 MiB = 1024 * 1024;
constexpr int Chunk = 32768;
constexpr int Frame = 65536;
constexpr int ImageLimit = 16 * MiB;
constexpr int TextLimit = MiB;

inline QString uid() { return QUuid::createUuid().toString(QUuid::WithoutBraces); }
inline QString join(const QString& parent, const QString& name) {
    return parent.isEmpty() ? name : parent + "/" + name;
}
inline bool safeName(const QString& name) {
    static const QRegularExpression invalid(R"win([<>:"/\\|?*\x00-\x1f]|[. ]$|^(?:con|aux|prn|nul|conin\$|conout\$|(?:lpt|com)[0-9¹²³]) *(?:\.|$))win",
        QRegularExpression::CaseInsensitiveOption);
    return !name.isEmpty() && name.size() <= 240 && name.isValidUtf16()
        && !name.startsWith(".ll-part-", Qt::CaseInsensitive) && !invalid.match(name).hasMatch();
}
inline bool safePath(const QString& relative) {
    if (relative.isEmpty()) return true;
    if (relative.size() > 2048 || relative.count('/') >= 48) return false;
    for (const auto& part : relative.split('/')) if (!safeName(part)) return false;
    return true;
}
inline bool plain(const QString& path) {
    const auto native = QDir::toNativeSeparators(path);
    auto attr = GetFileAttributesW(reinterpret_cast<LPCWSTR>(native.utf16()));
    return attr != INVALID_FILE_ATTRIBUTES && !(attr & FILE_ATTRIBUTE_REPARSE_POINT);
}
// Only this machine can map a virtual location to an absolute path.
inline const QString Computer = QStringLiteral(":computer:");
struct Location { QString key, title, path; bool disk; };
inline QList<Location> locations() {
    QList<Location> result;
    for (const auto& drive : QDir::drives()) {
        const auto path = drive.absoluteFilePath();
        const auto native = QDir::toNativeSeparators(path);
        const auto type = GetDriveTypeW(reinterpret_cast<LPCWSTR>(native.utf16()));
        if (type != DRIVE_FIXED && type != DRIVE_REMOVABLE) continue;
        const QStorageInfo storage(path);
        if (!storage.isReady() || !plain(path)) continue;
        const auto name = storage.name().isEmpty() ? QStringLiteral("本地磁盘") : storage.name();
        result.append({path.left(1).toUpper(), name + " (" + path.left(2) + ")", path, true});
    }
    const auto drives = result;
    auto add = [&](QString key, QString title, QStandardPaths::StandardLocation kind) {
        auto path = QDir::fromNativeSeparators(QStandardPaths::writableLocation(kind));
        if (path.size() < 3 || path.mid(1,2) != ":/") return;
        for (const auto& drive : drives) {
            if (!drive.disk || drive.path.compare(path.left(3),Qt::CaseInsensitive)) continue;
            auto resolved = drive.path;
            for (const auto& part : path.mid(3).split('/',Qt::SkipEmptyParts)) {
                resolved = QDir(resolved).filePath(part);
                if (!safeName(part) || !plain(resolved)) return;
            }
            if (!QFileInfo(path).isDir()) return;
            result.append({key,title,path,false}); return;
        }
    };
    add("Documents","我的文档",QStandardPaths::DocumentsLocation);
    add("Desktop","桌面",QStandardPaths::DesktopLocation);
    add("Pictures","图片",QStandardPaths::PicturesLocation);
    add("Downloads","下载",QStandardPaths::DownloadLocation);
    add("Music","音乐",QStandardPaths::MusicLocation);
    add("Videos","视频",QStandardPaths::MoviesLocation);
    return result;
}
// Never follow a junction, symlink, shortcut or device name supplied by a peer.
inline QString inside(const QString& root, const QString& relative, bool createDirs = false) {
    if (root == Computer) {
        if (!safePath(relative) || relative.isEmpty()) return {};
        const auto key = relative.section('/',0,0);
        for (const auto& place : locations()) {
            if (place.key == key) return inside(place.path,relative.mid(key.size()+1),createDirs);
        }
        return {};
    }
    if (!safePath(relative) || !QDir::isAbsolutePath(root) || root.startsWith("//") ||
        !QFileInfo(root).isDir() || !plain(root)) return {};
    QString path = root;
    if (!relative.isEmpty()) for (const auto& name : relative.split('/')) {
        path = QDir(path).filePath(name);
        if (createDirs && !QFileInfo::exists(path) && !QDir().mkdir(path)) return {};
        if (!plain(path) || QFileInfo(path).isSymLink() || (createDirs && !QFileInfo(path).isDir())) return {};
    }
    return path;
}
inline QString parentOf(const QString& path) {
    return path.contains('/') ? path.left(path.lastIndexOf('/')) : QString();
}
inline QByteArray decode(const QJsonValue& input) {
    return QByteArray::fromBase64(input.toString().toLatin1(), QByteArray::AbortOnBase64DecodingErrors);
}
inline QString encode(const QByteArray& input) { return QString::fromLatin1(input.toBase64()); }
inline QImage imageFromPng(const QByteArray& bytes) {
    if (bytes.isEmpty() || bytes.size() > ImageLimit) return {};
    QBuffer buf;
    buf.setData(bytes);
    buf.open(QIODevice::ReadOnly);
    QImageReader reader(&buf, "png");
    reader.setAutoDetectImageFormat(false);
    const auto size = reader.size();
    if (size.isEmpty() || size.width() > 16384 || size.height() > 16384 ||
        qint64(size.width()) * size.height() > 24 * MiB) return {};
    return reader.read();
}

struct FileJob {
    QString root, relative, checkpoint;
    qint64 size = 0, offset = 0, prefix = 0;
    QFile input;
    QFile previous;
    std::unique_ptr<QTemporaryFile> output;
    QCryptographicHash hash{QCryptographicHash::Sha256};
    bool openSource(const QString& base, const QString& path) {
        const auto file = inside(base, path);
        if (file.isEmpty() || !QFileInfo(file).isFile()) return false;
        input.setFileName(file);
        if (!input.open(QIODevice::ReadOnly)) return false;
        size = input.size();
        return size >= 0;
    }
    bool openTarget(const QString& base, const QString& path, qint64 length, const QByteArray& identity = {}) {
        if (length < 0 || length > (1LL << 43) || path.isEmpty() || !safePath(path)) return false;
        root = base; relative = path; size = length;
        const auto dir = inside(root, parentOf(path), true);
        if (dir.isEmpty()) return false;
        if (!identity.isEmpty()) {
            auto key = QCryptographicHash::hash(identity + '\0' + path.toUtf8() + '\0' + QByteArray::number(size),
                QCryptographicHash::Sha256).toHex();
            checkpoint = QDir(dir).filePath(".ll-part-" + QString::fromLatin1(key));
            previous.setFileName(checkpoint);
            if (plain(checkpoint) && previous.open(QIODevice::ReadOnly)) {
                prefix = previous.size();
                if (prefix <= 0 || prefix > size) { previous.close(); prefix = 0; }
            }
        }
        output = std::make_unique<QTemporaryFile>(QDir(dir).filePath(".ll-part-XXXXXX"));
        return output->open();
    }
    // Hash in bounded slices so a long prefix never delays the heartbeat.
    bool readPrefix() {
        auto& source = output ? previous : input;
        for (int n=0; n<32 && offset<prefix; ++n) {
            const auto part = source.read(qMin<qint64>(Chunk,prefix-offset));
            if (part.isEmpty()) return false;
            if (output) {
                if (!append(part)) return false;
            } else { hash.addData(part); offset += part.size(); }
        }
        if (offset==prefix && previous.isOpen()) previous.close();
        return true;
    }
    bool restart() {
        hash.reset(); offset = prefix = 0;
        return output ? (output->resize(0) && output->seek(0)) : input.seek(0);
    }
    void forget() {
        if (previous.isOpen()) previous.close();
        if (!checkpoint.isEmpty() && plain(checkpoint)) QFile::remove(checkpoint);
    }
    void preserve() {
        if (checkpoint.isEmpty() || !output || offset < prefix || !offset ||
            inside(root,parentOf(relative)).isEmpty() || !output->flush()) return;
        output->close();
        forget();
        if (output->rename(checkpoint)) output->setAutoRemove(false);
    }
    bool append(const QByteArray& chunk) {
        if (!output || chunk.isEmpty() || chunk.size() > Chunk || offset + chunk.size() > size ||
            output->write(chunk) != chunk.size()) return false;
        hash.addData(chunk);
        offset += chunk.size();
        return true;
    }
    QString finish(const QString& digest) {
        if (!output || offset != size || digest != QString::fromLatin1(hash.result().toHex()) ||
            !output->flush()) return {};
        const QString dir = inside(root, parentOf(relative));
        if (dir.isEmpty()) return {};
        const QFileInfo info(relative);
        const auto suffix = info.suffix().isEmpty() ? QString() : "." + info.suffix();
        output->close();
        for (int i = 0; i < 1000; ++i) {
            const auto name = i ? info.completeBaseName() + QString(" (%1)").arg(i) + suffix : info.fileName();
            const auto destination = QDir(dir).filePath(name);
            if (QFileInfo::exists(destination)) continue;
            if (!output->rename(destination)) return {};
            output->setAutoRemove(false);
            forget();
            return destination;
        }
        return {};
    }
};
}
