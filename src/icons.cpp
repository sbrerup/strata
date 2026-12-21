#include "icons.h"
#include <QSvgRenderer>
static QPixmap render(QString content, int sz) {
    QSvgRenderer svg(
        ("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'>" + content + "</svg>").toUtf8());
    QPixmap pix(sz, sz);
    pix.fill(Qt::transparent);
    QPainter p(&pix);
    svg.render(&p);
    return pix;
}
QIcon logo() {
    return QIcon(render("<path fill='#68ecc1' d='M1 6 12 0l11 6-11 6z'/><path fill='#4dcda9' d='m1 9 11 6 "
                        "11-6v4l-11 6L1 13z'/><path fill='#2c967f' d='m1 15 11 6 11-6v3l-11 6L1 18z'/>",
                        192));
}
QIcon icon(QString name, QString color) {
    static const QHash<QString, QString> paths{
        {"play", "M6 4Q6 2 8 3L21 11Q22.5 12 21 13L8 21Q6 22 6 20Z"},
        {"assist", "M10 3Q10 11 2 12Q10 13 10 21Q11 13 18 12Q11 11 10 3ZM19 2V8M16 5H22"},
        {"select", "M4 3l15 9-7 1-3 7z M14 16l5 5"},
        {"hand", "M6 13V6a1.6 1.6 0 013.2 0v5-7.5a1.6 1.6 0 013.2 0V11 5a1.6 1.6 0 013.2 0v6-3a1.6 1.6 0 "
                 "013.2 0v6q0 8-7 8-3.5 0-5.5-3l-4-6q-.6-2 1.3-2z"},
        {"build", "M12 2 3 7v10l9 5 9-5V7zM3 7l9 5 9-5M12 12v10m-5-7h3m-1.5-1.9v3.8"},
        {"erase", "M3 14 14 3q1-1 2 0l5 5q1 1 0 2L10 21H8l-5-5q-1-1 0-2zM7 10l7 7M10 21h11"},
        {"paint", "M10 13 19 3q3-2 2 2L13 16z M12 16q0 6-10 5 2-1 3-5 2-5 7 0z"},
        {"pick", "M14 5l2 2 4-4a2 2 0 0 1 2 3l-4 4 2 2-2 2-8-7zM12 9l-8 8-1 4 4-1 8-8"},
        {"fill", "M3 13 13 3l8 8-10 10q-1 1-2 0l-6-6q-1-1 0-2M5 11h15M4 2l8 8M20 16q-4 6 0 6t0-6"},
        {"line", "M4 17h4v4H4zM16 3h4v4h-4zM8 17l8-10"},
        {"box", "M12 2 3 7v10l9 5 9-5V7zM3 7l9 5 9-5M12 12v10"},
        {"cylinder", "M4 6a8 3.5 0 1 0 16 0 8 3.5 0 1 0-16 0v12a8 3.5 0 1 0 16 0V6"},
        {"sphere", "M2.5 12a9.5 9.5 0 1 0 19 0 9.5 9.5 0 1 0-19 0 M3 12c0 5 18 5 18 0 M12 3c-7 4-7 14 0 18"},
        {"paste", "M8 5H5v16h14V5h-3M8 3h8v4H8zM9 12h6m-6 4h4"},
        {"undo", "M9 5 3 11l6 6M3 11h11q7 0 7 8"},
        {"redo", "M15 5l6 6-6 6M21 11H10q-7 0-7 8"},
        {"save", "M3 4v16q0 1 1 1h16q1 0 1-1V7l-4-4H4q-1 0-1 1M7 3v6h9V3M7 21v-8h10v8"},
        {"export", "M12 16V3M7 8l5-5 5 5M3 15v5h18v-5"},
        {"down", "M6 9l6 6 6-6"},
        {"grid", "M4 4h16v16H4z M4 10h16M4 15h16M10 4v16M15 4v16"},
        {"focus", "M3 9V3h6m6 0h6v6m0 6v6h-6m-6 0H3v-6 M8 8h8v8H8z"},
        {"layers", "M2 7l10-5 10 5-10 5zM2 12l10 5 10-5M2 17l10 5 10-5"},
        {"search", "M17 10a7 7 0 1 0-14 0 7 7 0 1 0 14 0m-2 5 6 6"},
        {"library", "M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z"},
        {"star", "M12 2l3 6 7 1-5 5 1.2 7-6.2-3.3L5.8 21 7 14 2 9l7-1z"},
        {"settings", "M3 6h4m4 0h10M3 12h10m4 0h4M3 18h4m4 0h10M7 4h4v4H7zM13 10h4v4h-4zM7 16h4v4H7z"},
        {"palette", "M3 4h6v14a3 3 0 0 1-6 0zM9 10l5-5 4 4L9 18M6 21h15v-6h-9M6 18h.1M3 9h6"},
        {"list", "M9 6h12M9 12h12M9 18h12M3 6h1M3 12h1M3 18h1"},
        {"check", "M9 5H5v16h14V5h-4M9 3h6v4H9zM8 13l3 3 5-6"},
        {"axis", "M4 12h16M12 4v16M6 12a6 6 0 1 0 12 0 6 6 0 1 0-12 0"},
        {"help", "M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0M9 9a3 3 0 1 1 4 3l-1 1v1m0 3v.2"},
        {"edit", "M3 17 17 3l4 4L7 21H3zM14 6l4 4"},
        {"ruler", "M3 16 16 3l5 5L8 21zM7 12l2 2m1-5 3 3m0-6 2 2"},
        {"mouse", "M5 9a7 7 0 0 1 14 0v6a7 7 0 0 1-14 0zM12 6v4"},
        {"speed", "M3 18a10 10 0 1 1 18 0H3zM12 14l5-6M6 12h1m5-6v1"},
        {"open", "M3 18V5h7l2 3h8v3M3 20h16l3-9H6z"},
        {"new", "M4 12h16M12 4v16"},
        {"more", "M5 12h.2M12 12h.2M19 12h.2"},
        {"sun", "M7 12a5 5 0 1 0 10 0 5 5 0 1 0-10 0M12 1v2m11 9h-2m-9 11v-2M1 12h2M4 4l1.5 1.5M20 4l-1.5 "
                "1.5M4 20l1.5-1.5M20 20l-1.5-1.5"}};
    static QHash<QString, QIcon> cache;
    QString key = name + color;
    if (cache.contains(key))
        return cache.value(key);
    QIcon result;
    for (auto mode : {QIcon::Off, QIcon::On}) {
        auto stroke = mode == QIcon::On ? "#67e8bf" : color;
        auto xml = QString("<path d='%1' stroke='%2' stroke-width='1.8' fill='none' stroke-linejoin='round' "
                           "stroke-linecap='round'/>")
                       .arg(paths.value(name), stroke);
        result.addPixmap(render(xml, 72), QIcon::Normal, mode);
    }
    cache[key] = result;
    return result;
}
QString style() {
    return R"(
QWidget{color:#e0e5eb;font-size:13px;font-family:"Adwaita Sans","Noto Sans","Segoe UI";}
QMainWindow,QDialog,QMessageBox,#root,#rail,#side,#toolarea,QMenuBar{background:#1b1e24;}
#header,#bottom{background:#181b20;}
#divider{background:#31353c;}
#muted{color:#aab5c4;}
#tiny{color:#a7b3c5;font-size:12px;}
#heading{font-size:15px;font-weight:650;}
#wordmark,#brand{font-size:20px;font-weight:750;color:#f2f5f8;}
QToolTip{background:#111419;color:white;border:1px solid #474e59;padding:5px;border-radius:4px;}
QPushButton,QToolButton,QComboBox,QAbstractSpinBox,QLineEdit{background:#282c34;border:1px solid #383e48;padding:6px;border-radius:6px;min-height:18px;selection-background-color:#336858;}
QToolButton,QPushButton{padding:5px 9px;font-weight:550;}
QToolButton::menu-indicator,QPushButton::menu-indicator{image:none;width:0;}
QToolButton#plain,QPushButton#flat,QToolButton#railtool{background:transparent;border:1px solid transparent;}
QToolButton#railtool{font-size:11px;padding:0;color:#c4cdd9;}
QPushButton#sidebarTab{padding:5px 4px;background:transparent;border-color:transparent;color:#bec8d5;}
QPushButton#sidebarTab:hover{background:#2b3038;}
QPushButton#sidebarTab:checked{background:#203d39;border-color:#356457;color:#83eccd;}
QToolButton:hover,QPushButton:hover,QToolButton#plain:hover,QPushButton#flat:hover,QToolButton#railtool:hover,QComboBox:hover{background:#333842;}
QToolButton:checked,QToolButton#railtool:checked,QPushButton:checked,QPushButton#flat:checked{background:#1e403a;border:1px solid #316459;color:#6ce4c2;}
QPushButton#export{color:#102d27;background:#65e4bc;border:1px solid #7af1cb;font-weight:700;padding:7px 14px;}
QPushButton#export:hover{background:#84eeca;}
QPushButton#export:disabled{background:#282c34;border-color:#383e48;color:#78838f;}
QToolButton:pressed,QPushButton:pressed,QToolButton#plain:pressed,QPushButton#flat:pressed{background:#151a20;}
QPushButton#export:pressed{background:#41cda5;}
QPushButton:disabled,QToolButton:disabled,QComboBox:disabled,QAbstractSpinBox:disabled,QLineEdit:disabled,QCheckBox:disabled{color:#8290a2;}
QPushButton:disabled,QComboBox:disabled,QAbstractSpinBox:disabled{background:#20242a;border-color:#303640;}
QLineEdit,QAbstractSpinBox{background:#13161b;padding:6px 9px;}
QAbstractSpinBox{padding:4px 3px;}
QAbstractSpinBox::up-button,QAbstractSpinBox::down-button{width:18px;border:0;background:#252a32;}
QAbstractSpinBox::up-arrow{image:url(:/src/up.svg);width:10px;height:7px;}
QAbstractSpinBox::down-arrow,QComboBox::down-arrow{image:url(:/src/down.svg);width:10px;height:7px;}
QPlainTextEdit,QTextEdit{border:1px solid #3c4653;border-radius:6px;background:#14191f;padding:5px;selection-background-color:#336858;}
QLineEdit:focus,QPlainTextEdit:focus,QTextEdit:focus,QAbstractSpinBox:focus,QComboBox:focus{border:1px solid #65dfba;}
QPushButton:focus,QToolButton:focus,QPushButton#sidebarTab:focus,QPushButton#flat:focus,QToolButton#railtool:focus,QToolButton#plain:focus,QPushButton#export:focus{border:1px solid #b1dbff;}
QTabWidget::pane{background:#20242b;border:1px solid #373f4a;border-radius:5px;top:-1px;}
QTabBar::tab{color:#bdc7d4;background:#1b1e24;padding:8px 13px;border-bottom:2px solid #363d47;}
QTabBar::tab:hover{background:#2a3038;}
QTabBar::tab:selected{color:#82ebcd;background:#213332;border-bottom-color:#68e4be;}
QHeaderView{background:#232931;}
QAbstractItemView{gridline-color:#313c45;alternate-background-color:#1d2129;}
QAbstractItemView::item:hover:!selected{background:#27303a;}
QListWidget::item{padding:4px;}
QListWidget::item:selected,QTreeWidget::item:selected,QTableWidget::item:selected{background:#285049;color:#a6f5dd;}
QAbstractSpinBox::up-button:hover,QAbstractSpinBox::down-button:hover{background:#384456;}
QComboBox{padding:5px 10px;}
QComboBox::drop-down{border:none;width:20px;}
QListView,QTreeView,QTableView,QTextBrowser{background:#171a1f;border:none;selection-background-color:#254d46;selection-color:#7defca;}
QHeaderView::section,QTableCornerButton::section{background:#272c33;color:#d7dce4;padding:7px;border:0;}
#partsTree{background:#181b20;border-radius:6px;padding:4px;}
#partsTree::item{height:32px;padding:0 3px;border-radius:4px;}
#partsTree::item:selected{background:#254d46;color:#7defca;}
QMenu{background:#22262e;border:1px solid #424852;padding:5px;}
QMenu::item{padding:7px 24px;border-radius:4px;}
QMenu::item:selected,QComboBox QAbstractItemView::item:selected{background:#354148;}
QMenu::item:disabled{color:#8d97a6;}
QMenu::separator{background:#383d45;height:1px;margin:5px;}
QScrollBar:vertical{background:transparent;width:11px;margin:0;}
QScrollBar:horizontal{background:transparent;height:11px;margin:0;}
QScrollBar::handle:horizontal{background:#566172;min-width:32px;border-radius:4px;margin:2px;}
QScrollBar::add-line:horizontal,QScrollBar::sub-line:horizontal{width:0;}
QScrollBar::add-page:horizontal,QScrollBar::sub-page:horizontal{background:none;}
QScrollBar::handle:vertical{background:#566172;min-height:35px;border-radius:3px;margin:2px;}
QScrollBar::handle:hover{background:#8998aa;}
QScrollBar::add-line:vertical,QScrollBar::sub-line:vertical{height:0;}
QScrollBar::add-page:vertical,QScrollBar::sub-page:vertical{background:none;}
QSlider::groove:horizontal{height:4px;border-radius:2px;background:#414752;}
QSlider::sub-page:horizontal{background:#58d4af;border-radius:2px;}
QSlider::handle:horizontal{background:#68e4be;border-radius:7px;width:14px;margin:-5px 0;}
QCheckBox{spacing:8px;}
QCheckBox::indicator{background:#181b20;border:1px solid #525866;border-radius:4px;width:14px;height:14px;}
QCheckBox::indicator:checked{background:#68e4be;border-color:#73ebc7;image:url(:/src/checked.svg);}
QCheckBox::indicator:disabled{border-color:#444d5c;}
QCheckBox::indicator:checked:disabled{background:#6b827e;}
QCheckBox::indicator:focus,QCheckBox::indicator:hover{border-color:#addefc;}
QSlider::handle:horizontal:focus{background:#b4e1ff;}
QDockWidget::title{padding:7px;background:#222931;}
#float{background:#1d2128;border:1px solid #404650;border-radius:8px;}
#toast{background:rgba(15,22,30,242);color:#e5fff7;border:1px solid #466a61;padding:9px 16px;border-radius:7px;}
)";
}
