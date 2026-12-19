#include "tutorial.h"
#include "editor.h"

namespace {
struct Step {
    QString title, instructions, checkpoint, image, caption;
};

// The in-app guide and the illustrated walkthrough use the same Markdown.
// A level-two heading begins a lesson, a level-three heading begins a step,
// and the last quote in each step is its checkpoint.
class Tutorial : public QDockWidget {
    Editor &editor;
    QList<QList<Step>> lessons;
    int index = 0;
    QComboBox *chapter = new QComboBox;
    QLabel *progress = new QLabel;
    QProgressBar *meter = new QProgressBar;
    QScrollArea *scroll = new QScrollArea;
    QLabel *title = new QLabel, *body = new QLabel, *check = new QLabel;
    QPushButton *picture = new QPushButton, *back = new QPushButton("Back"), *next = new QPushButton;

    void read() {
        QFile file(":/TUTORIAL.md");
        if (!file.open(QIODevice::ReadOnly | QIODevice::Text))
            return;
        const QRegularExpression image(R"(!\[([^\]]*)\]\(([^)]+)\))");
        for (auto section : QString::fromUtf8(file.readAll()).split("\n## ").mid(1)) {
            auto parts = section.split("\n### ");
            const auto heading = parts.takeFirst().trimmed();
            QList<Step> steps;
            for (auto text : parts) {
                auto match = image.match(text);
                const auto path = match.captured(2), alt = match.captured(1);
                text.remove(image);
                steps.append({text.section('\n', 0, 0).trimmed(),
                              text.section('\n', 1).section("\n> ", 0, 0).trimmed(),
                              text.section("\n> ", 1).trimmed(), path, alt});
            }
            if (!steps.empty()) {
                lessons.append(steps);
                chapter->addItem(QString("%1.  %2").arg(lessons.size()).arg(heading));
            }
        }
    }

    const Step &current() const { return lessons.at(chapter->currentIndex()).at(index); }

    void openImage() {
        const auto &step = current();
        QDialog dialog(this);
        dialog.setWindowTitle(step.caption);
        auto layout = new QVBoxLayout(&dialog);
        auto image = new QLabel;
        const auto area = screen()->availableGeometry().size() * .82;
        QPixmap full(":/" + step.image);
        image->setPixmap(
            full.scaled(area.boundedTo(full.size()), Qt::KeepAspectRatio, Qt::SmoothTransformation));
        layout->addWidget(image);
        auto close = new QDialogButtonBox(QDialogButtonBox::Close);
        connect(close, &QDialogButtonBox::rejected, &dialog, &QDialog::reject);
        layout->addWidget(close);
        dialog.exec();
        editor.v->setFocus();
    }

    void display(int lesson, int number) {
        QSignalBlocker block(chapter);
        chapter->setCurrentIndex(lesson);
        index = number;
        const auto &step = current();
        int count = lessons.at(lesson).size();
        progress->setText(QString("STEP %1 OF %2").arg(index + 1).arg(count));
        meter->setRange(0, count);
        meter->setValue(index + 1);
        title->setText(step.title);
        auto paragraphs = step.instructions.split("\n\n");
        body->setText(paragraphs.join("\n\n\u00a0\n\n"));
        check->setText(step.checkpoint);
        picture->setVisible(!step.image.isEmpty());
        if (!step.image.isEmpty()) {
            auto pixmap =
                QPixmap(":/" + step.image).scaled(264, 164, Qt::KeepAspectRatio, Qt::SmoothTransformation);
            picture->setIcon(QIcon(pixmap));
            picture->setIconSize(pixmap.size());
            picture->setFixedHeight(pixmap.height() + 8);
            picture->setAccessibleName("Enlarge image · " + step.caption);
            picture->setToolTip(step.caption + "\nClick to enlarge");
        }
        back->setEnabled(lesson || index);
        next->setText(index + 1 < count             ? "Next step"
                      : lesson + 1 < lessons.size() ? "Next lesson"
                                                    : "Finish");
        scroll->verticalScrollBar()->setValue(0);
        editor.v->setFocus();
    }

  public:
    explicit Tutorial(Editor &e) : QDockWidget("Builder tutorial", &e), editor(e) {
        setObjectName("tutorialDock");
        setAllowedAreas(Qt::LeftDockWidgetArea | Qt::RightDockWidgetArea);
        auto content = new QWidget;
        content->setMinimumWidth(296);
        content->setMaximumWidth(408);
        auto layout = new QVBoxLayout(content);
        layout->setContentsMargins(14, 14, 14, 14);
        layout->setSpacing(12);
        chapter->setObjectName("tutorialLesson");
        chapter->setAccessibleName("Lesson");
        chapter->setSizeAdjustPolicy(QComboBox::AdjustToMinimumContentsLengthWithIcon);
        layout->addWidget(chapter);
        auto status = new QHBoxLayout;
        progress->setStyleSheet("color:#7bdfc2; font-size:11px; font-weight:700;");
        status->addWidget(progress);
        meter->setTextVisible(false);
        meter->setFixedHeight(4);
        meter->setStyleSheet(
            "QProgressBar{border:0;background:#373e47;} QProgressBar::chunk{background:#65e4bc;}");
        status->addWidget(meter, 1);
        layout->addLayout(status);
        scroll->setFrameShape(QFrame::NoFrame);
        scroll->setWidgetResizable(true);
        scroll->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
        auto page = new QWidget;
        page->setStyleSheet("background:#1b1e24;");
        auto column = new QVBoxLayout(page);
        column->setContentsMargins(0, 0, 5, 0);
        column->setSpacing(15);
        for (auto label : {title, body, check}) {
            label->setWordWrap(true);
            label->setTextFormat(Qt::MarkdownText);
            label->setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Minimum);
        }
        title->setObjectName("tutorialTitle");
        title->setStyleSheet("font-size:20px; font-weight:700;");
        column->addWidget(title);
        picture->setObjectName("tutorialImage");
        picture->setCursor(Qt::PointingHandCursor);
        picture->setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Fixed);
        picture->setStyleSheet("QPushButton{padding:0;border:1px solid #373e47;background:#15191e;}"
                               "QPushButton:hover{border-color:#65e4bc;}");
        column->addWidget(picture);
        body->setStyleSheet("font-size:15px;");
        column->addWidget(body);
        check->setStyleSheet(
            "font-size:14px; background:#1e3834; color:#b6f2df; border-left:3px solid #65e4bc; padding:10px;");
        column->addWidget(check);
        column->addStretch();
        scroll->setWidget(page);
        layout->addWidget(scroll, 1);
        auto controls = new QHBoxLayout;
        back->setObjectName("tutorialBack");
        next->setObjectName("tutorialNext");
        next->setStyleSheet("QPushButton{color:#102d27;background:#65e4bc;font-weight:700;}"
                            "QPushButton:hover{background:#84eeca;}");
        controls->addWidget(back);
        controls->addWidget(next, 1);
        layout->addLayout(controls);
        setWidget(content);
        read();
        if (lessons.empty()) {
            title->setText("Tutorial unavailable");
            back->setEnabled(false);
            next->setEnabled(false);
            return;
        }
        connect(chapter, &QComboBox::currentIndexChanged, this, [this](int i) { display(i, 0); });
        connect(picture, &QPushButton::clicked, this, [this] { openImage(); });
        connect(back, &QPushButton::clicked, this, [this] {
            int i = chapter->currentIndex();
            if (index)
                display(i, index - 1);
            else if (i)
                display(i - 1, lessons.at(i - 1).size() - 1);
        });
        connect(next, &QPushButton::clicked, this, [this] {
            int i = chapter->currentIndex();
            if (index + 1 < lessons.at(i).size())
                display(i, index + 1);
            else if (i + 1 < lessons.size())
                display(i + 1, 0);
            else
                close();
        });
        display(0, 0);
    }
};
} // namespace

void showTutorial(Editor &editor) {
    auto panel = editor.findChild<QDockWidget *>("tutorialDock");
    if (!panel) {
        panel = new Tutorial(editor);
        editor.addDockWidget(Qt::LeftDockWidgetArea, panel);
        if (editor.width() < 1300) {
            panel->setAttribute(Qt::WA_DontShowOnScreen, editor.testing);
            panel->setFloating(true);
            panel->resize(336, qMin(690, editor.height() - 90));
            panel->move(editor.mapToGlobal(QPoint(18, 60)));
        } else {
            editor.resizeDocks({panel}, {336}, Qt::Horizontal);
        }
    }
    panel->show();
    panel->raise();
    editor.v->setFocus();
}
