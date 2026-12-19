#pragma once
#include "world.h"
#include <QtWidgets>

struct Editor;

class PartsPanel : public QWidget {
    Editor &editor;
    QTreeWidget *tree;
    QLabel *empty, *details, *instructions;
    QPushButton *frame, *stack, *edit, *remove, *refreshCopies, *create, *settings;
    QList<Part> shown;
    std::pair<int, int> current() const;
    void controls();
    void updateLinked();
    void configurePart();
    void selectCurrent(bool focus);

  public:
    explicit PartsPanel(Editor &editor);
    void refresh();
    void choose(int index);
};
