#include "ollama.h"

#include <QCoreApplication>
#include <QDebug>
#include <QTcpServer>
#include <QTimer>

int main(int argc, char **argv) {
    QCoreApplication app(argc, argv);
    app.setApplicationName("AvacadoohRuntimeCheck");
    QTcpServer unused;
    if (!unused.listen(QHostAddress::LocalHost)) return 1;
    const QUrl offline(QString("http://127.0.0.1:%1").arg(unused.serverPort()));
    unused.close();
    Ollama engine(nullptr, offline);
    QString response;
    const auto model = QStringLiteral("qwen2.5:0.5b");
    QObject::connect(&engine, &Ollama::progress, [](const QString &status, int percent) {
        static QString last;
        static int lastPercent = -1;
        if (status != last || percent == 100 || percent - lastPercent >= 10) {
            if (status.startsWith("Downloading Ollama") && percent > 0 && percent < 100
                && lastPercent >= 0 && percent - lastPercent < 10) return;
            qInfo().noquote() << status << percent;
            last = status;
            lastPercent = percent;
        }
    });
    QObject::connect(&engine, &Ollama::modelReady, &app, [&](const QString &loaded) {
        if (loaded != model) {
            app.exit(1);
            return;
        }
        engine.chat(model, {QJsonObject{{"role", "user"}, {"content", "Reply with one word: hello."}}});
    });
    QObject::connect(&engine, &Ollama::responseText, &app, [&](const QString &text) { response += text; });
    QObject::connect(&engine, &Ollama::chatFinished, &app, [&](bool completed) {
        qInfo().noquote() << "Model reply:" << response.trimmed();
        app.exit(completed && !response.trimmed().isEmpty() ? 0 : 1);
    });
    QObject::connect(&engine, &Ollama::failed, &app, [&](const QString &message) {
        qCritical().noquote() << message;
        app.exit(1);
    });
    QTimer::singleShot(12 * 60 * 1000, &app, [&app] {
        qCritical() << "Timed out waiting for the model flow.";
        app.exit(1);
    });
    QTimer::singleShot(0, &app, [&] { engine.downloadAndLoad(model); });
    return app.exec();
}
