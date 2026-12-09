#include "ollama.h"

#include <QApplication>
#include <QCommandLineParser>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QFont>
#include <QFrame>
#include <QIcon>
#include <QJsonDocument>
#include <QLabel>
#include <QLineEdit>
#include <QLockFile>
#include <QMainWindow>
#include <QMessageBox>
#include <QPlainTextEdit>
#include <QProgressBar>
#include <QPushButton>
#include <QSaveFile>
#include <QSet>
#include <QShortcut>
#include <QSplitter>
#include <QStandardPaths>
#include <QStorageInfo>
#include <QSysInfo>
#include <QTextBrowser>
#include <QThread>
#include <QTimer>
#include <QTreeWidget>
#include <QVBoxLayout>

#ifdef Q_OS_WIN
#include <windows.h>
#include <dxgi.h>
#elif defined(Q_OS_LINUX)
#include <unistd.h>
#endif

namespace {
qint64 memoryBytes() {
#ifdef Q_OS_WIN
    MEMORYSTATUSEX stats{};
    stats.dwLength = sizeof(stats);
    if (GlobalMemoryStatusEx(&stats)) return static_cast<qint64>(stats.ullTotalPhys);
#elif defined(Q_OS_LINUX)
    const auto pages = sysconf(_SC_PHYS_PAGES);
    const auto size = sysconf(_SC_PAGESIZE);
    if (pages > 0 && size > 0) return static_cast<qint64>(pages) * size;
#endif
    return 0;
}

QString graphicsDevice() {
#ifdef Q_OS_WIN
    IDXGIFactory1 *factory = nullptr;
    if (FAILED(CreateDXGIFactory1(IID_PPV_ARGS(&factory)))) return {};
    QString selected;
    qint64 dedicated = -1;
    for (UINT index = 0; ; ++index) {
        IDXGIAdapter1 *adapter = nullptr;
        if (FAILED(factory->EnumAdapters1(index, &adapter))) break;
        DXGI_ADAPTER_DESC1 info{};
        if (SUCCEEDED(adapter->GetDesc1(&info)) && !(info.Flags & DXGI_ADAPTER_FLAG_SOFTWARE)
            && static_cast<qint64>(info.DedicatedVideoMemory) > dedicated) {
            selected = QString::fromWCharArray(info.Description);
            dedicated = static_cast<qint64>(info.DedicatedVideoMemory);
        }
        adapter->Release();
    }
    factory->Release();
    return selected;
#else
    QSet<QString> devices;
    const QDir drm("/sys/class/drm");
    for (const auto &entry : drm.entryList({"card*"}, QDir::Dirs | QDir::NoDotAndDotDot)) {
        QFile file(drm.filePath(entry + "/device/vendor"));
        if (!file.open(QIODevice::ReadOnly)) continue;
        const auto vendor = file.readAll().trimmed();
        if (vendor == "0x10de") devices.insert("NVIDIA graphics");
        if (vendor == "0x1002") devices.insert("AMD graphics");
        if (vendor == "0x8086") devices.insert("Intel graphics");
    }
    auto names = devices.values();
    names.sort();
    return names.join(" / ");
#endif
}

QString gib(qint64 bytes) {
    return QString::number(bytes / 1073741824.0, 'f', 1) + " GiB";
}

QLabel *label(const QString &text, const QString &style = {}) {
    auto *widget = new QLabel(text);
    widget->setTextFormat(Qt::PlainText);
    if (!style.isEmpty()) widget->setObjectName(style);
    return widget;
}

QString displayName(const QJsonObject &model) {
    return model.value("label").toString(model.value("id").toString());
}

QString preferencesFile(const Ollama &engine) {
    return QDir(engine.dataPath()).filePath("native-chats.json");
}
}

class DesktopWindow final : public QMainWindow {
public:
    DesktopWindow() {
        setWindowTitle(tr("Avacadooh"));
        resize(1170, 780);
        setMinimumSize(660, 520);
        QDir().mkpath(engine.dataPath());
        QFile modelFile(":/models.json");
        if (modelFile.open(QIODevice::ReadOnly)) catalog = QJsonDocument::fromJson(modelFile.readAll()).array();
        restore();
        buildUi();
        connectActions();
        connectEngine();
        listModels();
        restoreTranscript();
        engine.discoverModels();
    }

private:
    void buildUi() {
        auto *root = new QWidget;
        auto *outer = new QVBoxLayout(root);
        outer->setContentsMargins(20, 18, 20, 16);
        outer->setSpacing(12);
        setCentralWidget(root);

        auto *header = new QHBoxLayout;
        auto *mark = new QLabel;
        mark->setPixmap(QIcon(":/icon.png").pixmap(36, 36));
        header->addWidget(mark);
        header->addWidget(label(tr("Avacadooh"), "brand"));
        header->addStretch();

        const auto memory = memoryBytes();
        QStringList specs{tr("%1 CPU threads").arg(qMax(1, QThread::idealThreadCount()))};
        if (memory > 0) specs << tr("%1 RAM").arg(gib(memory));
        const QStorageInfo storage(QFileInfo(engine.dataPath()).isDir() ? engine.dataPath() : QDir::homePath());
        if (storage.isReady() && storage.bytesAvailable() >= 0)
            specs << tr("%1 free").arg(gib(storage.bytesAvailable()));
        auto *hardware = label(specs.join("  ·  "), "muted");
        const auto gpu = graphicsDevice();
        if (!gpu.isEmpty()) hardware->setToolTip(gpu);
        header->addWidget(hardware);
        outer->addLayout(header);

        auto *splitter = new QSplitter;
        splitter->setChildrenCollapsible(false);
        auto *sidebar = new QFrame;
        sidebar->setObjectName("panel");
        sidebar->setMinimumWidth(270);
        auto *sideLayout = new QVBoxLayout(sidebar);
        sideLayout->setContentsMargins(14, 14, 14, 14);
        sideLayout->setSpacing(9);
        sideLayout->addWidget(label(tr("Models"), "heading"));
        search = new QLineEdit;
        search->setPlaceholderText(tr("Find a model"));
        search->setClearButtonEnabled(true);
        search->setAccessibleName(tr("Find a model"));
        sideLayout->addWidget(search);
        models = new QTreeWidget;
        models->setHeaderLabels({tr("Model"), tr("Status")});
        models->setRootIsDecorated(false);
        models->setUniformRowHeights(true);
        models->setColumnWidth(0, 172);
        models->setAccessibleName(tr("Ollama models"));
        sideLayout->addWidget(models, 1);
        modelInfo = label({}, "muted");
        modelInfo->setWordWrap(true);
        sideLayout->addWidget(modelInfo);
        choose = new QPushButton(tr("Download and use"));
        choose->setObjectName("primary");
        sideLayout->addWidget(choose);
        splitter->addWidget(sidebar);

        auto *thread = new QFrame;
        thread->setObjectName("panel");
        auto *chatLayout = new QVBoxLayout(thread);
        chatLayout->setContentsMargins(16, 14, 16, 14);
        chatLayout->setSpacing(10);
        auto *threadHeader = new QHBoxLayout;
        activeLabel = label(tr("Chat"), "heading");
        threadHeader->addWidget(activeLabel, 1);
        clear = new QPushButton(tr("New chat"));
        threadHeader->addWidget(clear);
        chatLayout->addLayout(threadHeader);
        transcript = new QTextBrowser;
        transcript->setAccessibleName(tr("Chat transcript"));
        transcript->document()->setDocumentMargin(14);
        chatLayout->addWidget(transcript, 1);
        prompt = new QPlainTextEdit;
        prompt->setPlaceholderText(tr("Message your model"));
        prompt->setAccessibleName(tr("Message your model"));
        prompt->setTabChangesFocus(true);
        prompt->setMaximumHeight(105);
        chatLayout->addWidget(prompt);
        auto *actions = new QHBoxLayout;
        actions->addStretch();
        stop = new QPushButton(tr("Stop"));
        stop->hide();
        send = new QPushButton(tr("Send"));
        send->setObjectName("primary");
        actions->addWidget(stop);
        actions->addWidget(send);
        chatLayout->addLayout(actions);
        splitter->addWidget(thread);
        splitter->setStretchFactor(0, 0);
        splitter->setStretchFactor(1, 1);
        splitter->setSizes({330, 800});
        outer->addWidget(splitter, 1);

        status = label(tr("Select a model to get started."), "muted");
        status->setWordWrap(true);
        outer->addWidget(status);
        progress = new QProgressBar;
        progress->setTextVisible(false);
        progress->setFixedHeight(7);
        progress->hide();
        outer->addWidget(progress);

        setStyleSheet(R"(
            QMainWindow, QSplitter { background: #101410; }
            QWidget { color: #edf1e8; font-size: 14px; }
            QLabel#brand { font-size: 21px; font-weight: 700; }
            QLabel#heading { font-size: 17px; font-weight: 650; }
            QLabel#muted { color: #aeb9ac; }
            QFrame#panel { background: #172018; border: 1px solid #354437; border-radius: 10px; }
            QTreeWidget, QLineEdit, QPlainTextEdit, QTextBrowser {
                background: #101610; border: 1px solid #344236; border-radius: 6px;
                selection-background-color: #375741;
            }
            QLineEdit, QPlainTextEdit { padding: 7px; }
            QLineEdit:focus, QPlainTextEdit:focus, QTreeWidget:focus { border-color: #86c591; }
            QTreeWidget::item { padding: 8px 4px; }
            QTreeWidget::item:selected { background: #36523a; color: #f1faf0; }
            QHeaderView::section { padding: 6px; background: #202b21; color: #bac8b9; border: 0; }
            QPushButton { background: #29372b; border: 1px solid #485a4a; border-radius: 6px; padding: 7px 14px; }
            QPushButton:hover { background: #344936; }
            QPushButton#primary { background: #92d69a; color: #102313; border-color: #92d69a; font-weight: 650; }
            QPushButton#primary:hover { background: #b0e7b4; border-color: #b0e7b4; }
            QPushButton:disabled, QPushButton#primary:disabled { background: #242e25; color: #9da99c; border-color: #354237; }
            QProgressBar { border: none; border-radius: 3px; background: #29382b; }
            QProgressBar::chunk { border-radius: 3px; background: #92d69a; }
        )");
    }

    void connectActions() {
        connect(search, &QLineEdit::textChanged, this, [this] { listModels(); });
        connect(models, &QTreeWidget::currentItemChanged, this, [this] { updateActions(); });
        connect(models, &QTreeWidget::itemDoubleClicked, this, [this] {
            if (choose->isEnabled()) choose->click();
        });
        connect(choose, &QPushButton::clicked, this, [this] {
            const auto id = selection();
            if (id.isEmpty()) return;
            setBusy(true);
            if (installed.contains(id)) engine.load(id);
            else engine.downloadAndLoad(id);
        });
        connect(prompt, &QPlainTextEdit::textChanged, this, [this] { updateActions(); });
        connect(send, &QPushButton::clicked, this, [this] { sendMessage(); });
        connect(new QShortcut(QKeySequence("Ctrl+Return"), this), &QShortcut::activated,
                this, [this] { if (send->isEnabled()) sendMessage(); });
        connect(stop, &QPushButton::clicked, &engine, &Ollama::stopChat);
        connect(clear, &QPushButton::clicked, this, [this] {
            if (!conversation.isEmpty() && QMessageBox::question(
                    this, tr("Start a new chat?"), tr("This clears the current conversation.")) != QMessageBox::Yes)
                return;
            conversation = {};
            save();
            restoreTranscript();
        });
    }

    void connectEngine() {
        connect(&engine, &Ollama::catalogChanged, this, [this](const QJsonArray &items) {
            installed.clear();
            for (const auto &item : items) {
                const auto model = item.toObject();
                const auto id = model.value("name").toString(model.value("model").toString());
                if (!id.isEmpty()) installed.insert(id, model);
            }
            listModels();
        });
        connect(&engine, &Ollama::progress, this, [this](const QString &message, int percent) {
            status->setText(message);
            progress->setRange(0, percent < 0 ? 0 : 100);
            if (percent >= 0) progress->setValue(qBound(0, percent, 100));
            progress->show();
        });
        connect(&engine, &Ollama::modelReady, this, [this](const QString &model) {
            activeModel = model;
            save();
            setBusy(false);
            status->setText(tr("%1 is ready.").arg(model));
            restoreTranscript();
            prompt->setFocus();
        });
        connect(&engine, &Ollama::responseText, this, [this](const QString &text) {
            answer += text;
            auto cursor = transcript->textCursor();
            cursor.movePosition(QTextCursor::End);
            cursor.insertText(text);
            transcript->setTextCursor(cursor);
            transcript->ensureCursorVisible();
        });
        connect(&engine, &Ollama::chatFinished, this, [this](bool completed) {
            if (!answer.isEmpty()) conversation.append(QJsonObject{{"role", "assistant"}, {"content", answer}});
            save();
            setBusy(false);
            status->setText(completed ? tr("Ready") : tr("Response stopped."));
        });
        connect(&engine, &Ollama::failed, this, [this](const QString &message) {
            if (chatting) {
                if (!answer.isEmpty()) conversation.append(QJsonObject{{"role", "assistant"}, {"content", answer}});
                save();
                restoreTranscript();
            }
            setBusy(false);
            status->setText(message);
        });
    }

    void listModels() {
        const auto oldSelection = selection();
        const auto query = search->text().trimmed();
        models->clear();
        QSet<QString> shown;
        QTreeWidgetItem *selected = nullptr;
        const auto add = [&](const QString &id, const QString &title, const QJsonObject &details) {
            if (!query.isEmpty() && !title.contains(query, Qt::CaseInsensitive) && !id.contains(query, Qt::CaseInsensitive))
                return;
            auto *item = new QTreeWidgetItem(models, {title, installed.contains(id) ? tr("Installed") : tr("Download")});
            item->setData(0, Qt::UserRole, id);
            item->setData(0, Qt::UserRole + 1, details);
            item->setToolTip(0, id);
            if (id == oldSelection || (oldSelection.isEmpty() && id == activeModel)) selected = item;
        };
        for (const auto &value : catalog) {
            const auto model = value.toObject();
            const auto id = model.value("id").toString();
            shown.insert(id);
            add(id, displayName(model), model);
        }
        for (auto id : installed.keys()) {
            if (!shown.contains(id)) add(id, id, {});
        }
        if (!selected && models->topLevelItemCount()) selected = models->topLevelItem(0);
        if (selected) models->setCurrentItem(selected);
        updateActions();
    }

    QString selection() const {
        const auto *item = models->currentItem();
        return item ? item->data(0, Qt::UserRole).toString() : QString{};
    }

    void updateActions() {
        const auto model = selection();
        const bool exists = installed.contains(model);
        choose->setText(exists ? tr("Use model") : tr("Download and use"));
        choose->setEnabled(!busy && !model.isEmpty());
        send->setEnabled(!busy && !activeModel.isEmpty() && !prompt->toPlainText().trimmed().isEmpty());
        clear->setEnabled(!busy);
        QStringList parts;
        if (const auto *current = models->currentItem()) {
            const auto details = current->data(0, Qt::UserRole + 1).toJsonObject();
            const auto size = exists ? installed.value(model).value("size").toInteger() : 0;
            const auto ram = details.value("ramGb").toInt();
            if (size > 0) parts << gib(size);
            else if (!details.value("size").toString().isEmpty()) parts << details.value("size").toString();
            if (ram > 0) {
                parts << tr("%1 GB RAM recommended").arg(ram);
                const auto bytes = memoryBytes();
                if (bytes > 0 && bytes < (ram - 1LL) * 1073741824LL)
                    parts << tr("May exceed available memory");
            }
        }
        modelInfo->setText(parts.join(" · "));
    }

    void setBusy(bool value) {
        busy = value;
        if (!value) {
            chatting = false;
            stop->hide();
            progress->hide();
        }
        updateActions();
    }

    void sendMessage() {
        const auto message = prompt->toPlainText().trimmed();
        if (busy || message.isEmpty() || activeModel.isEmpty()) return;
        prompt->clear();
        conversation.append(QJsonObject{{"role", "user"}, {"content", message}});
        save();
        chatting = true;
        answer.clear();
        setBusy(true);
        stop->show();
        restoreTranscript();
        appendTurn(QStringLiteral("assistant"), {});
        engine.chat(activeModel, conversation);
    }

    void appendTurn(const QString &role, const QString &text) {
        auto cursor = transcript->textCursor();
        cursor.movePosition(QTextCursor::End);
        if (!transcript->document()->isEmpty()) cursor.insertText("\n\n");
        QTextCharFormat heading;
        heading.setFontWeight(QFont::Bold);
        heading.setForeground(QColor("#a8dbad"));
        cursor.insertText(role == "user" ? tr("You") : tr("Avacadooh"), heading);
        QTextCharFormat body;
        body.setForeground(QColor("#edf1e8"));
        cursor.insertText("\n" + text, body);
        transcript->setTextCursor(cursor);
    }

    void restoreTranscript() {
        activeLabel->setText(activeModel.isEmpty() ? tr("Chat") : activeModel);
        transcript->clear();
        for (const auto &value : conversation) {
            const auto turn = value.toObject();
            appendTurn(turn.value("role").toString(), turn.value("content").toString());
        }
        if (conversation.isEmpty())
            transcript->setPlaceholderText(activeModel.isEmpty() ? tr("Choose a model on the left to start chatting.") : tr("Send a message to start a conversation."));
    }

    void restore() {
        QFile file(preferencesFile(engine));
        if (!file.open(QIODevice::ReadOnly)) return;
        const auto state = QJsonDocument::fromJson(file.readAll()).object();
        conversation = state.value("messages").toArray();
        activeModel = state.value("model").toString();
    }

    void save() {
        QSaveFile file(preferencesFile(engine));
        if (!file.open(QIODevice::WriteOnly)) return;
        file.write(QJsonDocument(QJsonObject{{"model", activeModel}, {"messages", conversation}}).toJson(QJsonDocument::Compact));
        file.commit();
    }

    Ollama engine;
    QJsonArray catalog;
    QJsonArray conversation;
    QMap<QString, QJsonObject> installed;
    QString activeModel;
    QString answer;
    bool busy = false;
    bool chatting = false;
    QLineEdit *search = nullptr;
    QTreeWidget *models = nullptr;
    QLabel *modelInfo = nullptr;
    QLabel *activeLabel = nullptr;
    QLabel *status = nullptr;
    QPushButton *choose = nullptr;
    QPushButton *clear = nullptr;
    QPushButton *send = nullptr;
    QPushButton *stop = nullptr;
    QTextBrowser *transcript = nullptr;
    QPlainTextEdit *prompt = nullptr;
    QProgressBar *progress = nullptr;
};

int main(int argc, char **argv) {
    QApplication app(argc, argv);
    app.setApplicationName("Avacadooh");
    app.setApplicationVersion("2.0.0");
    app.setDesktopFileName("org.avacadooh.Avacadooh");
    app.setWindowIcon(QIcon(":/icon.png"));
    QCommandLineParser arguments;
    arguments.addHelpOption();
    arguments.addVersionOption();
    arguments.addOption({"smoke-test", "Open the desktop window and exit after startup."});
    arguments.process(app);
    const auto data = QStandardPaths::writableLocation(QStandardPaths::AppLocalDataLocation);
    QDir().mkpath(data);
    QLockFile instance(QDir(data).filePath("desktop.lock"));
    if (!instance.tryLock()) {
        QMessageBox::information(nullptr, QObject::tr("Avacadooh"), QObject::tr("Avacadooh is already open."));
        return 1;
    }
    DesktopWindow window;
    window.show();
    if (arguments.isSet("smoke-test"))
        QTimer::singleShot(300, &app, &QApplication::quit);
    return app.exec();
}
