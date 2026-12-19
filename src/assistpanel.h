#pragma once
#include <QtWidgets>
struct Editor;
class QNetworkAccessManager;
namespace assist {
class LocalAgent;
}

class AssistPanel : public QWidget {
    Editor &e;
    QNetworkAccessManager *transport;
    QPlainTextEdit *prompt;
    QComboBox *provider;
    QLabel *scope, *status, *referenceLabel, *explain, *connected;
    QPushButton *clearImage, *resume, *go, *settings, *disconnectCodex;
    assist::LocalAgent *local;
    QPushButton *localSettings, *localReview;
    QJsonObject codexAccount;
    QList<QPushButton *> examples;
    QImage reference;
    QJsonArray palette;
    enum class Source { Prompt, Resume, Agent, File };
    void run(Source source = Source::Prompt, QString filePlan = {});
    void updateLocal();
    void updateProvider();
    void editMemory();
    void loadReference();

  public:
    explicit AssistPanel(Editor &editor, QNetworkAccessManager *transport = nullptr);
    void refresh();
    void reset();
    void open();
    void localAgent();
    void reviewFile(const QString &path);
};
