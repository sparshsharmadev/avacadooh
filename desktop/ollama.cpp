#include "ollama.h"

#include <QCryptographicHash>
#include <QDir>
#include <QFileInfo>
#include <QJsonDocument>
#include <QNetworkProxy>
#include <QNetworkReply>
#include <QStandardPaths>
#include <QStorageInfo>
#include <QSysInfo>
#include <QTcpServer>
#include <QTimer>
#include <utility>

namespace {
constexpr auto standardBase = "http://127.0.0.1:11434";
constexpr auto runtimeVersion = "v0.40.21";
constexpr int apiTimeout = 4000;
constexpr int streamTimeout = 120000;

struct Asset {
    const char *file;
    const char *sha256;
};

Asset runtimeAsset() {
#ifdef Q_OS_WIN
    if (QSysInfo::buildCpuArchitecture() == "x86_64") {
        return {"ollama-windows-amd64.zip", "fa72024c5efea1161a595d09838e045f2a100feb8ab0c01f4d5b3c9d92c64130"};
    }
#elif defined(Q_OS_LINUX)
    const QString architecture = QSysInfo::buildCpuArchitecture();
    if (architecture == "x86_64") {
        return {"ollama-linux-amd64.tar.zst", "cd138f8e33433ad7d5c227859e7dc04f6333e69fb1ad1729da5d972602064d7b"};
    }
    if (architecture == "arm64") {
        return {"ollama-linux-arm64.tar.zst", "3c1ea88ea926ff2996ded5d2062a4fca3cccde198b2b3997603b10d121a8be67"};
    }
#endif
    return {nullptr, nullptr};
}

QString binaryPath(const QString &runtime) {
#ifdef Q_OS_WIN
    return QDir(runtime).filePath("ollama.exe");
#else
    return QDir(runtime).filePath("bin/ollama");
#endif
}

QString executable(const QString &name) {
    return QStandardPaths::findExecutable(name);
}

QString apiError(QNetworkReply *reply, const QJsonObject &body) {
    const auto error = body.value("error").toString();
    return error.isEmpty() && reply->error() != QNetworkReply::NoError ? reply->errorString() : error;
}
}

Ollama::Ollama(QObject *parent, QUrl endpoint)
    : QObject(parent), base(endpoint.isEmpty() ? QUrl(QString::fromLatin1(standardBase)) : std::move(endpoint)) {
    api.setProxy(QNetworkProxy::NoProxy);
    connect(&server, &QProcess::errorOccurred, this, [this](QProcess::ProcessError error) {
        if (pending && error == QProcess::FailedToStart)
            failSetup(tr("Could not start Ollama. %1").arg(server.errorString()));
    });
}

Ollama::~Ollama() {
    stopping = true;
    const auto processes = {&extractor, &server};
    for (auto *process : processes) {
        if (process->state() != QProcess::NotRunning) {
            process->kill();
            process->waitForFinished(1500);
        }
    }
}

QString Ollama::dataPath() const {
    return QStandardPaths::writableLocation(QStandardPaths::AppLocalDataLocation);
}

QString Ollama::installedRuntime() const {
    const auto managed = binaryPath(QDir(dataPath()).filePath(QString("runtime/") + runtimeVersion));
    if (QFileInfo(managed).isExecutable())
        return managed;
#ifdef Q_OS_WIN
    const auto existing = QDir(qEnvironmentVariable("LOCALAPPDATA")).filePath("Programs/Ollama/ollama.exe");
    if (QFileInfo(existing).isExecutable())
        return existing;
#endif
    return executable("ollama");
}

void Ollama::probe(std::function<void(bool)> done) {
    QNetworkRequest request(base.resolved(QUrl("/api/tags")));
    request.setTransferTimeout(apiTimeout);
    auto *reply = api.get(request);
    connect(reply, &QNetworkReply::finished, this, [this, reply, done = std::move(done)] {
        const auto body = QJsonDocument::fromJson(reply->readAll()).object();
        const auto models = body.value("models");
        const bool online = reply->error() == QNetworkReply::NoError && models.isArray();
        reply->deleteLater();
        if (online) emit catalogChanged(models.toArray());
        done(online);
    });
}

void Ollama::discoverModels() {
    probe([](bool) {});
}

void Ollama::whenReady(std::function<void()> action) {
    if (pending) return;
    pending = std::move(action);
    emit progress(tr("Checking Ollama…"));
    probe([this](bool online) {
        if (online) {
            ready();
            return;
        }
        const auto binary = installedRuntime();
        if (binary.isEmpty()) installRuntime();
        else startRuntime(binary);
    });
}

void Ollama::ready() {
    if (!pending || stopping) return;
    auto action = std::exchange(pending, {});
    action();
}

void Ollama::failSetup(const QString &message) {
    pending = {};
    staging.reset();
    if (!stopping) emit failed(message);
}

void Ollama::startRuntime(const QString &binary) {
    if (!QDir().mkpath(dataPath())) {
        failSetup(tr("Could not create the app’s data folder."));
        return;
    }
    QTcpServer port;
    if (!port.listen(QHostAddress::LocalHost)) {
        failSetup(tr("Could not reserve a local port for Ollama."));
        return;
    }
    const auto address = QString("127.0.0.1:%1").arg(port.serverPort());
    port.close();
    base = QUrl("http://" + address);
    emit progress(tr("Starting Ollama…"));

    if (server.state() != QProcess::NotRunning) {
        server.kill();
        server.waitForFinished(1500);
    }
    auto environment = QProcessEnvironment::systemEnvironment();
    environment.insert("OLLAMA_HOST", address);
    environment.insert("OLLAMA_NO_CLOUD", "1");
    server.setProcessEnvironment(environment);
    server.setStandardOutputFile(QDir(dataPath()).filePath("ollama.log"));
    server.setProcessChannelMode(QProcess::MergedChannels);
#ifdef Q_OS_WIN
    server.setCreateProcessArgumentsModifier([](QProcess::CreateProcessArguments *arguments) {
        arguments->flags |= 0x08000000; // CREATE_NO_WINDOW
    });
#endif
    startup.start();
    server.start(binary, {"serve"});
    QTimer::singleShot(250, this, &Ollama::waitForServer);
}

void Ollama::waitForServer() {
    if (!pending || stopping) return;
    if (server.state() == QProcess::NotRunning || startup.hasExpired(45000)) {
        base = QUrl(QString::fromLatin1(standardBase));
        failSetup(tr("Ollama could not start. Its log is in %1.").arg(QDir::toNativeSeparators(dataPath())));
        return;
    }
    probe([this](bool online) {
        if (online) ready();
        else QTimer::singleShot(400, this, &Ollama::waitForServer);
    });
}

void Ollama::installRuntime() {
    const auto asset = runtimeAsset();
    if (!asset.file) {
        failSetup(tr("This build cannot install the Ollama runtime for your processor."));
        return;
    }
    if (!QDir().mkpath(dataPath())) {
        failSetup(tr("Could not create the app’s data folder."));
        return;
    }
    const QStorageInfo storage(dataPath());
    if (storage.isReady() && storage.bytesAvailable() >= 0 && storage.bytesAvailable() < 5LL * 1024 * 1024 * 1024) {
        failSetup(tr("Free at least 5 GiB for Ollama setup, plus space for the selected model."));
        return;
    }
    staging = std::make_unique<QTemporaryDir>(QDir(dataPath()).filePath("runtime-XXXXXX"));
    if (!staging->isValid()) {
        failSetup(tr("Could not create a temporary runtime folder."));
        return;
    }

    archive.setFileName(staging->filePath(QString::fromLatin1(asset.file)));
    if (!archive.open(QIODevice::WriteOnly)) {
        failSetup(tr("Could not save Ollama. %1").arg(archive.errorString()));
        return;
    }
    archiveError.clear();
    archiveHash = std::make_unique<QCryptographicHash>(QCryptographicHash::Sha256);
    const auto url = QString("https://github.com/ollama/ollama/releases/download/%1/%2")
                         .arg(QString::fromLatin1(runtimeVersion), QString::fromLatin1(asset.file));
    QNetworkRequest request{QUrl(url)};
    request.setTransferTimeout(60000);
    auto *reply = downloads.get(request);
    emit progress(tr("Downloading Ollama…"), 0);
    connect(reply, &QIODevice::readyRead, this, [this, reply] { drainDownload(reply); });
    connect(reply, &QNetworkReply::downloadProgress, this, [this](qint64 bytes, qint64 total) {
        emit progress(tr("Downloading Ollama · %1 MiB").arg(bytes / 1048576),
                      total > 0 ? static_cast<int>(bytes * 100 / total) : -1);
    });
    connect(reply, &QNetworkReply::finished, this, [this, reply, asset] {
        drainDownload(reply);
        const bool saved = archive.flush();
        archive.close();
        const auto error = apiError(reply, {});
        const auto digest = archiveHash->result().toHex();
        archiveHash.reset();
        reply->deleteLater();
        if (!archiveError.isEmpty() || !saved || !error.isEmpty()) {
            const auto detail = !archiveError.isEmpty() ? archiveError : !error.isEmpty() ? error : archive.errorString();
            failSetup(tr("Ollama download failed. %1").arg(detail));
            return;
        }
        if (digest != asset.sha256) {
            failSetup(tr("The Ollama archive did not match the official checksum. Try again."));
            return;
        }

        const auto target = staging->filePath("runtime");
        QDir().mkpath(target);
#ifdef Q_OS_WIN
        const QString tar = QDir(qEnvironmentVariable("SystemRoot", "C:/Windows")).filePath("System32/tar.exe");
#else
        const auto tar = executable("tar");
#endif
        if (tar.isEmpty()) {
            failSetup(tr("The system tar extractor is missing."));
            return;
        }

        emit progress(tr("Extracting Ollama…"));
        disconnect(&extractor, nullptr, this, nullptr);
        connect(&extractor, &QProcess::errorOccurred, this, [this](QProcess::ProcessError error) {
            if (!stopping && error == QProcess::FailedToStart)
                failSetup(tr("Could not run the archive extractor. %1").arg(extractor.errorString()));
        }, Qt::SingleShotConnection);
        connect(&extractor, &QProcess::finished, this, [this, target](int code, QProcess::ExitStatus status) {
            if (stopping || !pending) return;
            if (code != 0 || status != QProcess::NormalExit || !QFileInfo(binaryPath(target)).isExecutable()) {
                failSetup(tr("Could not extract Ollama. %1").arg(QString::fromUtf8(extractor.readAllStandardError()).trimmed()));
                return;
            }
            const auto runtimeRoot = QDir(dataPath()).filePath("runtime");
            const auto installed = QDir(runtimeRoot).filePath(runtimeVersion);
            if (!QDir().mkpath(runtimeRoot)
                || (!QDir().rename(target, installed) && !QFileInfo(binaryPath(installed)).isExecutable())) {
                failSetup(tr("Could not move the Ollama runtime into the app’s data folder."));
                return;
            }
            staging.reset();
            startRuntime(binaryPath(installed));
        }, Qt::SingleShotConnection);
        extractor.start(tar, {"-xf", archive.fileName(), "-C", target});
    });
}

void Ollama::drainDownload(QNetworkReply *reply) {
    if (!archiveError.isEmpty()) return;
    const auto bytes = reply->readAll();
    if (archive.write(bytes) != bytes.size()) {
        archiveError = archive.errorString();
        reply->abort();
        return;
    }
    archiveHash->addData(bytes);
}

QNetworkReply *Ollama::post(const QString &path, const QJsonObject &body, int timeout) {
    QNetworkRequest request(base.resolved(QUrl(path)));
    request.setHeader(QNetworkRequest::ContentTypeHeader, "application/json");
    request.setTransferTimeout(timeout);
    return api.post(request, QJsonDocument(body).toJson(QJsonDocument::Compact));
}

void Ollama::stream(const QString &path, const QJsonObject &body, const EventHandler &event, const Completion &finish) {
    auto *reply = post(path, body, streamTimeout);
    if (path == "/api/chat") chatReply = reply;
    auto buffer = std::make_shared<QByteArray>();
    auto error = std::make_shared<QString>();
    const auto consume = [reply, buffer, error, event](bool finished) {
        buffer->append(reply->readAll());
        if (finished && !buffer->isEmpty() && !buffer->endsWith('\n')) buffer->append('\n');
        for (auto boundary = buffer->indexOf('\n'); boundary >= 0; boundary = buffer->indexOf('\n')) {
            const auto line = buffer->left(boundary).trimmed();
            buffer->remove(0, boundary + 1);
            if (line.isEmpty() || !error->isEmpty()) continue;
            QJsonParseError parseError;
            const auto update = QJsonDocument::fromJson(line, &parseError).object();
            if (parseError.error != QJsonParseError::NoError) {
                *error = QObject::tr("Ollama returned an unreadable response.");
                continue;
            }
            *error = update.value("error").toString();
            if (error->isEmpty()) *error = event(update);
        }
    };
    connect(reply, &QIODevice::readyRead, this, [consume] { consume(false); });
    connect(reply, &QNetworkReply::finished, this, [this, reply, consume, error, finish] {
        consume(true);
        if (chatReply == reply) chatReply = nullptr;
        if (error->isEmpty()) *error = apiError(reply, {});
        reply->deleteLater();
        finish(*error);
    });
}

void Ollama::downloadAndLoad(const QString &model) {
    whenReady([this, model] {
        emit progress(tr("Downloading %1…").arg(model), 0);
        auto completed = std::make_shared<bool>(false);
        stream("/api/pull", {{"model", model}, {"stream", true}},
               [this, model, completed](const QJsonObject &event) {
                   const auto status = event.value("status").toString();
                   if (status == "success") *completed = true;
                   const auto total = event.value("total").toInteger();
                   const auto bytes = event.value("completed").toInteger();
                   emit progress(tr("%1 · %2").arg(model, status),
                                 total > 0 ? static_cast<int>(bytes * 100 / total) : -1);
                   return QString{};
               },
               [this, model, completed](const QString &error) {
                   if (!error.isEmpty() || !*completed) {
                       emit failed(error.isEmpty() ? tr("The model download ended early. Try again.") : error);
                       return;
                   }
                   discoverModels();
                   loadReadyModel(model);
               });
    });
}

void Ollama::load(const QString &model) {
    whenReady([this, model] { loadReadyModel(model); });
}

void Ollama::loadReadyModel(const QString &model) {
    emit progress(tr("Loading %1 into memory…").arg(model));
    auto *reply = post("/api/generate", {
        {"model", model}, {"prompt", ""}, {"stream", false}, {"keep_alive", "5m"},
        {"options", QJsonObject{{"num_ctx", 2048}}}
    }, streamTimeout);
    connect(reply, &QNetworkReply::finished, this, [this, reply, model] {
        const auto info = QJsonDocument::fromJson(reply->readAll()).object();
        const auto error = apiError(reply, info);
        reply->deleteLater();
        if (!error.isEmpty() || !info.value("done").toBool()) {
            emit failed(error.isEmpty() ? tr("Ollama could not confirm the model was loaded.") : error);
            return;
        }
        emit modelReady(model);
    });
}

void Ollama::chat(const QString &model, const QJsonArray &messages) {
    if (chatReply) return;
    cancelled = false;
    whenReady([this, model, messages] {
        if (cancelled) {
            emit chatFinished(false);
            return;
        }
        emit progress(tr("Generating a response…"));
        auto completed = std::make_shared<bool>(false);
        stream("/api/chat", {{"model", model}, {"messages", messages}, {"stream", true},
                              {"options", QJsonObject{{"num_ctx", 2048}}}},
               [this, completed](const QJsonObject &event) {
                   if (event.value("done").toBool()) *completed = true;
                   const auto text = event.value("message").toObject().value("content").toString();
                   if (!text.isEmpty()) emit responseText(text);
                   return QString{};
               },
               [this, completed](const QString &error) {
                   if (!cancelled && (!error.isEmpty() || !*completed)) {
                       emit failed(error.isEmpty() ? tr("The response ended early.") : error);
                   } else {
                       emit chatFinished(!cancelled && *completed);
                   }
               });
    });
}

void Ollama::stopChat() {
    cancelled = true;
    if (chatReply) chatReply->abort();
}
