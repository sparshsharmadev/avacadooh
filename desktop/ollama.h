#pragma once

#include <QElapsedTimer>
#include <QFile>
#include <QJsonArray>
#include <QJsonObject>
#include <QNetworkAccessManager>
#include <QProcess>
#include <QTemporaryDir>
#include <functional>
#include <memory>

class QCryptographicHash;

class Ollama : public QObject {
    Q_OBJECT
public:
    explicit Ollama(QObject *parent = nullptr, QUrl endpoint = {});
    ~Ollama() override;

    void discoverModels();
    void downloadAndLoad(const QString &model);
    void load(const QString &model);
    void chat(const QString &model, const QJsonArray &messages);
    void stopChat();
    QString dataPath() const;

signals:
    void catalogChanged(const QJsonArray &models);
    void progress(const QString &message, int percent = -1);
    void modelReady(const QString &model);
    void responseText(const QString &text);
    void chatFinished(bool completed);
    void failed(const QString &message);

private:
    using EventHandler = std::function<QString(const QJsonObject &)>;
    using Completion = std::function<void(const QString &)>;

    void whenReady(std::function<void()> action);
    void probe(std::function<void(bool)> done);
    void installRuntime();
    void startRuntime(const QString &binary);
    void waitForServer();
    void ready();
    void failSetup(const QString &message);
    void loadReadyModel(const QString &model);
    void stream(const QString &path, const QJsonObject &body, const EventHandler &event, const Completion &finish);
    QNetworkReply *post(const QString &path, const QJsonObject &body, int timeout);
    void drainDownload(QNetworkReply *reply);
    QString installedRuntime() const;

    QNetworkAccessManager api;
    QNetworkAccessManager downloads;
    QUrl base;
    QProcess server;
    QProcess extractor;
    QElapsedTimer startup;
    std::function<void()> pending;
    std::unique_ptr<QTemporaryDir> staging;
    std::unique_ptr<QCryptographicHash> archiveHash;
    QFile archive;
    QString archiveError;
    QNetworkReply *chatReply = nullptr;
    bool cancelled = false;
    bool stopping = false;
};
