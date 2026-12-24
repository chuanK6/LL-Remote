#include "llsharing.h"
#include "lltransfer.h"
#include "../backend/identitymanager.h"
#include <QApplication>
#include <QClipboard>
#include <QMimeData>
#include <QTimer>
#include <QProcess>
#include <QNetworkProxy>
#include <QSslConfiguration>
#include <QSslEllipticCurve>
#include <QElapsedTimer>
#include <QStandardPaths>
#include <QFileDialog>
#include <QInputDialog>
#include <QLabel>
#include <QMessageBox>
#include <QTextDocument>
#include <QPainter>
#include <QPainterPath>
#include <QResizeEvent>
#include <QCheckBox>
#include <QComboBox>
#include <QStyledItemDelegate>
#include <QPushButton>
#include <QProgressBar>
#include <QTreeWidget>
#include <QHeaderView>
#include <QBoxLayout>
#include <QCloseEvent>
#include <QDropEvent>
#include <QPointer>
#include <QQueue>
#include <QShortcut>
#include <QStyle>
#include <QDirIterator>
#include <QDateTime>
#include <QHostInfo>
#include <QSplitter>
#include <QScreen>
#include <QLineEdit>
#include <QScrollBar>

namespace LLSharing {
namespace {
thread_local std::unique_ptr<QProcess> fileHelper, clipboardHelper;
thread_local QString launchError;
}
void stopHelper(std::unique_ptr<QProcess>& helper) {
    if (helper) {
        helper->write("close\n");
        helper->closeWriteChannel();
        if (!helper->waitForFinished(700)) helper->kill();
        helper.reset();
    }
}
void closeClipboard() { stopHelper(clipboardHelper); }
bool clipboardRunning() { return bool(clipboardHelper); }
void closeFiles() { stopHelper(fileHelper); }
void closeClient() {
    closeClipboard();
    closeFiles();
    launchError.clear();
}
void tick() {
    if (clipboardHelper && clipboardHelper->state() == QProcess::NotRunning) clipboardHelper.reset();
    auto& helper = fileHelper;
    if (helper && helper->state() == QProcess::NotRunning) {
        if (helper->exitCode() != 0 || helper->exitStatus() != QProcess::NormalExit)
            launchError = QStringLiteral("共享窗口启动失败，请检查两端完整程序。");
        helper.reset();
    }
}
bool running() { return bool(fileHelper); }
QString lastError() { return launchError; }
void launch(const QJsonObject& config) {
    tick();
    const bool clipboard = config["clipboard"].toBool();
    auto& helper = clipboard ? clipboardHelper : fileHelper;
    if (helper) { helper->write("show\n"); return; }
    if (!clipboard) launchError.clear();
    helper = std::make_unique<QProcess>();
    auto env = QProcessEnvironment::systemEnvironment();
    env.remove("LLREMOTE_PIPE_NAME");
    env.remove("LLREMOTE_SESSION_TOKEN");
    env.insert("LLREMOTE_SHARE_CLIENT", "1");
    env.insert("LLREMOTE_SHARE_PARENT", QString::number(QCoreApplication::applicationPid()));
    env.insert("LLREMOTE_SHARE_CONFIG", encode(QJsonDocument(config).toJson(QJsonDocument::Compact)));
    helper->setProcessEnvironment(env);
    if (!clipboard) QObject::connect(helper.get(), &QProcess::errorOccurred, helper.get(), [](QProcess::ProcessError) {
        launchError = QStringLiteral("无法启动共享窗口。");
    });
    helper->start(QCoreApplication::applicationFilePath(), {"--ll-share-client"});
    if (!clipboard) helper->write("show\n");
}

namespace {
QString displaySize(qint64 bytes) {
    return QLocale().formattedDataSize(bytes, 1, QLocale::DataSizeTraditionalFormat);
}
struct Task {
    QString source, dest, base;
    bool upload = false, folder = false;
    qint64 size = -1;
    QTreeWidgetItem* row = nullptr;
};
// Never let a device name, progress message or long filename widen the window.
class ElidedLabel final : public QLabel {
public:
    explicit ElidedLabel(const QString& value) {
        setTextFormat(Qt::PlainText);
        setSizePolicy(QSizePolicy::Ignored,QSizePolicy::Preferred);
        setFullText(value);
    }
    void setFullText(const QString& value) {
        full = value;
        setToolTip(Qt::convertFromPlainText(full));
        setAccessibleName(full);
        updateText();
    }
protected:
    void resizeEvent(QResizeEvent* event) override {
        QLabel::resizeEvent(event);
        updateText();
    }
private:
    void updateText() { setText(fontMetrics().elidedText(full,Qt::ElideMiddle,contentsRect().width())); }
    QString full;
};

enum class FolderAction { Back, Up, Refresh, NewFolder };
QIcon folderIcon(FolderAction action) {
    // Draw the same strokes on all supported Windows fonts and scale factors.
    QPixmap pixmap(48,48);
    pixmap.setDevicePixelRatio(2);
    pixmap.fill(Qt::transparent);
    QPainter painter(&pixmap);
    painter.setRenderHint(QPainter::Antialiasing);
    painter.setPen(QPen(QColor("#34445c"),1.9,Qt::SolidLine,Qt::RoundCap,Qt::RoundJoin));
    QPainterPath path;
    switch (action) {
    case FolderAction::Back:
        path.moveTo(19,12); path.lineTo(5,12);
        path.moveTo(12,5); path.lineTo(5,12); path.lineTo(12,19);
        break;
    case FolderAction::Up:
        path.moveTo(12,19); path.lineTo(12,5);
        path.moveTo(5,12); path.lineTo(12,5); path.lineTo(19,12);
        break;
    case FolderAction::Refresh:
        painter.drawArc(QRect(4,4,16,16), 36*16, 292*16);
        path.moveTo(19,3); path.lineTo(19,8); path.lineTo(14,8);
        break;
    case FolderAction::NewFolder:
        path.moveTo(3,18); path.lineTo(3,6); path.quadTo(3,4,5,4);
        path.lineTo(10,4); path.lineTo(13,7); path.lineTo(19,7);
        path.quadTo(21,7,21,9); path.lineTo(21,18); path.quadTo(21,20,19,20);
        path.lineTo(5,20); path.quadTo(3,20,3,18);
        path.moveTo(9,13); path.lineTo(15,13); path.moveTo(12,10); path.lineTo(12,16);
        break;
    }
    painter.drawPath(path);
    painter.end();
    return QIcon(pixmap);
}

class DropdownItem final : public QStyledItemDelegate {
    QComboBox* combo;
public:
    explicit DropdownItem(QComboBox* owner) : QStyledItemDelegate(owner), combo(owner) {}
    QSize sizeHint(const QStyleOptionViewItem& option, const QModelIndex& index) const override {
        return QStyledItemDelegate::sizeHint(option,index) + QSize(32,12);
    }
    void paint(QPainter* painter, const QStyleOptionViewItem& option, const QModelIndex& index) const override {
        // The popup selection follows the pointer or arrow keys before the user commits.
        const bool checked = index.row() == combo->currentIndex();
        const bool highlighted = option.state & QStyle::State_Selected;
        const QRect row = option.rect.adjusted(3,1,-3,-1);
        painter->save();
        painter->setRenderHint(QPainter::Antialiasing);
        painter->setPen(Qt::NoPen);
        painter->setBrush(QColor(checked ? "#eaf1ff" : highlighted ? "#eef2f7" : "#ffffff"));
        painter->drawRoundedRect(row,5,5);
        auto font = option.font;
        if (checked) {
            font.setWeight(QFont::DemiBold);
            painter->setPen(QPen(QColor("#205dda"),2,Qt::SolidLine,Qt::RoundCap,Qt::RoundJoin));
            const int x = row.right()-14, y = row.center().y();
            painter->drawPolyline(QPolygon({{x-5,y},{x-2,y+3},{x+5,y-4}}));
        }
        painter->setFont(font);
        painter->setPen(QColor(checked ? "#174fc5" : "#162338"));
        const QRect text = row.adjusted(8,0,-26,0);
        painter->drawText(text,Qt::AlignVCenter | Qt::AlignLeft,
                          painter->fontMetrics().elidedText(index.data().toString(),Qt::ElideMiddle,text.width()));
        painter->restore();
    }
};

class Dropdown final : public QComboBox {
public:
    Dropdown() { setItemDelegate(new DropdownItem(this)); }
protected:
    void paintEvent(QPaintEvent* event) override {
        QComboBox::paintEvent(event);
        QPainter painter(this);
        painter.setRenderHint(QPainter::Antialiasing);
        painter.setPen(QPen(QColor(isEnabled() ? "#5c6c83" : "#8995a8"),1.6,Qt::SolidLine,Qt::RoundCap,Qt::RoundJoin));
        const int x=width()-15, y=height()/2;
        painter.drawPolyline(QPolygon({{x-4,y-2},{x,y+2},{x+4,y-2}}));
    }
};

class FileList final : public QTreeWidget {
public:
    explicit FileList(QString emptyText) : hint(emptyText) {
        setTextElideMode(Qt::ElideMiddle);
        setHorizontalScrollMode(QAbstractItemView::ScrollPerPixel);
        setRootIsDecorated(false);
        setUniformRowHeights(true);
        header()->setStretchLastSection(false);
    }
    void setHint(QString text) {
        hint = text;
        viewport()->update();
    }
protected:
    void resizeEvent(QResizeEvent* event) override {
        QTreeWidget::resizeEvent(event);
        // The transfer queue uses six columns. Only compact the two file panes.
        if (columnCount()==4) setColumnHidden(1,width()<510);
    }
    void paintEvent(QPaintEvent* event) override {
        QTreeWidget::paintEvent(event);
        if (topLevelItemCount() || hint.isEmpty()) return;
        QPainter painter(viewport());
        painter.setPen(QColor("#5c6c83"));
        painter.drawText(viewport()->rect().adjusted(8,0,-8,0), Qt::AlignCenter | Qt::TextWordWrap, hint);
    }
private:
    QString hint;
};

struct Pane {
    FileList* list = nullptr;
    QComboBox* title = nullptr;
    QPushButton *back = nullptr, *up = nullptr, *create = nullptr, *send = nullptr;
    QCheckBox* all = nullptr;
    QString path;
    QStringList history;
    QList<Location> places;
};

class SharingWindow : public QWidget {
public:
    QPointer<QSslSocket> net;
    const bool host;
    const bool clipboardOnly;
    bool authorized = false, stopped = false, paused = false, sending = false, streaming = false;
    bool retryClipboard = false;
    QString root, currentId, listId, clipType;
    QByteArray incoming, clipIn, clipOut;
    qint64 clipSize = 0, clipOffset = 0, serial = 0, received = 0;
    DWORD sequence = 0, incomingSequence = 0;
    QElapsedTimer clock, progressClock;
    qint64 lastSeen = 0, lastPing = 0, nextWrite = 0, lastProgress = 0, nextScan = 0;
    QTimer timer;
    QComboBox *speed;
    QLabel* status;
    ElidedLabel *detail, *remoteName;
    QPointer<QMessageBox> confirmation;
    QTreeWidget* tasks = nullptr;
    QPushButton *resume, *clearFinished;
    QPushButton *pause, *cancel, *copyReceived;
    QProgressBar* progress;
    QWidget* browser;
    Pane local, remote;
    QQueue<Task> queue;
    QQueue<Task> selection;
    DWORD selectionSequence = 0;
    QString lastReceived;
    Task current;
    std::unique_ptr<FileJob> job;
    bool checking = false;
    QString expectedPrefix;
    int completed = 0;

    QLabel* label(QString value) {
        auto widget = new QLabel(value);
        widget->setTextFormat(Qt::PlainText);
        widget->setWordWrap(true);
        widget->setTextInteractionFlags(Qt::TextSelectableByMouse);
        return widget;
    }
    template<class Fn> QPushButton* button(QBoxLayout* box, QString title, Fn fn) {
        auto widget = new QPushButton(title);
        box->addWidget(widget);
        connect(widget, &QPushButton::clicked, this, fn);
        return widget;
    }
    SharingWindow(QSslSocket* socket, bool server, bool clipboard = false) : net(socket), host(server), clipboardOnly(clipboard) {
        setWindowTitle("文件传输");
        setAcceptDrops(!host);
        root = Computer;
        setStyleSheet(R"(
            QWidget { font: 14px "Microsoft YaHei UI"; color: #162338; }
            QWidget#surface { background: #f5f7fb; }
            QWidget#card { background: #fff; border: 1px solid #dfe5ee; border-radius: 10px; }
            QLabel { background: transparent; }
            QLabel#heading { font-size: 17px; font-weight: bold; }
            QLabel#badge, QLabel#remote { background: #eaf1ff; color: #174fc5; border-radius: 6px; padding: 4px 8px; font-size: 13px; }
            QLabel#remote { background: #e5f7ef; color: #087657; }
            QLabel#queue { font-weight: bold; font-size: 15px; }
            QLabel#detail { font-size: 13px; color: #5c6c83; }
            QTreeWidget { background: #fff; border: none; border-top: 1px solid #e9edf3; outline: none; }
            QTreeWidget::item { height: 34px; padding: 0 4px; }
            QTreeWidget::item:hover { background: #f5f7fb; }
            QTreeWidget::item:selected { background: #eaf1ff; color: #174fc5; }
            QTreeWidget::item:focus { border: 1px solid #356eed; }
            QHeaderView::section { background: #f7f9fc; color: #5c6c83; border: none; padding: 7px 6px; font-size: 13px; }
            QPushButton { border: 1px solid transparent; background: transparent; border-radius: 6px; min-height: 20px; padding: 5px 9px; color: #34445c; }
            QPushButton:hover { background: #eaf1ff; color: #174fc5; }
            QPushButton:pressed { background: #d9e7ff; }
            QPushButton:disabled { color: #8995a8; }
            QPushButton#tool { padding: 1px; min-height: 28px; min-width: 28px; }
            QPushButton#primary { background: #205dda; color: white; padding: 6px 14px; }
            QPushButton#primary:hover { background: #174fc5; }
            QPushButton#primary:pressed { background: #103fa7; }
            QPushButton#primary:disabled { background: #e1e7f0; color: #718197; }
            QPushButton#danger:enabled { color: #b72a39; }
            QPushButton#danger:hover:enabled { background: #fff0f1; }
            QPushButton:focus, QPushButton#primary:focus, QComboBox:focus { border: 1px solid #356eed; }
            QComboBox, QLineEdit { background: white; border: 1px solid #cbd4e1; border-radius: 6px; padding: 5px 8px; }
            QComboBox::drop-down { border: none; width: 26px; }
            QComboBox::down-arrow { image: none; }
            QComboBox:hover { border-color: #94a5bd; }
            QComboBox:on { border-color: #356eed; }
            QComboBox QAbstractItemView { background: white; border: 1px solid #94a5bd; padding: 3px 0; outline: none; }
            QProgressBar { border: none; background: #e9edf3; }
            QProgressBar::chunk { background: #205dda; }
            QCheckBox::indicator, QTreeWidget::indicator { width: 16px; height: 16px; }
            QScrollBar:vertical { width: 9px; background: transparent; }
            QScrollBar::handle:vertical { background: #cbd4e1; border-radius: 4px; min-height: 28px; }
            QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical { height: 0px; }
        )");
        setObjectName("surface");
        auto main = new QVBoxLayout(this);
        main->setContentsMargins(18,14,18,10); main->setSpacing(8);
        browser = new QWidget;
        auto split = new QSplitter(Qt::Vertical);
        split->setChildrenCollapsible(false); split->setHandleWidth(14);
        main->addWidget(split,1);
        split->addWidget(browser);
        setupBrowser();
        browser->setEnabled(false);
        auto bottom = new QWidget; bottom->setObjectName("card");
        split->addWidget(bottom);
        auto queueLayout = new QVBoxLayout(bottom);
        queueLayout->setContentsMargins(1,1,1,1); queueLayout->setSpacing(0);
        auto actions = new QHBoxLayout; actions->setContentsMargins(12,6,10,6); actions->setSpacing(4);
        queueLayout->addLayout(actions);
        auto heading = label("传输列表"); heading->setObjectName("queue"); heading->setWordWrap(false);
        actions->addWidget(heading); actions->addStretch();
        speed = new Dropdown;
        speed->setAccessibleName("传输限速");
        speed->addItems({"限速 1 MB/s", "限速 4 MB/s", "限速 10 MB/s", "不限速"});
        speed->setMinimumWidth(136);
        speed->setCurrentIndex(1);
        actions->addWidget(speed);
        connect(speed,&QComboBox::currentIndexChanged,this,[this] {
            if (authorized && !host && !clipboardOnly) send({{"op","speed"},{"index",speed->currentIndex()}});
        });
        pause = button(actions,"全部暂停",[this] { pauseTransfer(true); });
        resume = button(actions,"全部继续",[this] { pauseTransfer(false); });
        cancel = button(actions,"全部取消",[this] {
            confirmInterruption("取消全部传输？","正在传输和排队中的任务都将取消。","取消全部传输",[this] {
                if (busy()) fail("已取消传输");
            });
        });
        cancel->setObjectName("danger");
        for (auto b : {pause,resume,cancel}) b->setEnabled(false);
        clearFinished = button(actions,"清除已结束",[this] {
            for (int i = tasks->topLevelItemCount()-1; i >= 0; --i)
                if (tasks->topLevelItem(i)->data(0,Qt::UserRole).toBool()) delete tasks->takeTopLevelItem(i);
            clearFinished->setEnabled(false);
            if (!busy()) detail->setFullText({});
        });
        clearFinished->setEnabled(false);
        tasks = new FileList("暂无传输任务。在两侧打开目录，选择文件或文件夹后点击发送。");
        tasks->setAccessibleName("传输列表");
        tasks->setHeaderLabels({"名称","状态","大小","发送路径","接收路径","操作"});
        auto header = tasks->header();
        header->setMinimumSectionSize(76);
        for (int i : {0,3,4}) header->setSectionResizeMode(i,QHeaderView::Stretch);
        tasks->setColumnWidth(1,160); tasks->setColumnWidth(2,102); tasks->setColumnWidth(5,78);
        queueLayout->addWidget(tasks,1);
        split->setSizes({440,205});
        progress = new QProgressBar;
        progress->setAccessibleName("当前任务进度");
        progress->setRange(0,1000); progress->setValue(0); progress->setTextVisible(false); progress->setFixedHeight(3);
        queueLayout->addWidget(progress);
        auto footer = new QHBoxLayout; main->addLayout(footer);
        status = label("正在连接远端…");
        detail = new ElidedLabel(""); detail->setObjectName("detail");
        footer->addWidget(status); footer->addWidget(detail,1);
        copyReceived = button(footer,"复制已收文件",[this] {
            if (!authorized || lastReceived.isEmpty() || !plain(lastReceived)) return;
            auto mime = new QMimeData;
            mime->setUrls({QUrl::fromLocalFile(lastReceived)});
            QApplication::clipboard()->setMimeData(mime);
            sequence = GetClipboardSequenceNumber();
            detail->setFullText("已复制 " + QFileInfo(lastReceived).fileName() + "，可在资源管理器中粘贴");
        });
        copyReceived->setEnabled(false);
        setMinimumSize(850,500);
        resize(QSize(1200,740).boundedTo(screen()->availableGeometry().size()-QSize(40,80)));
        clock.start();
        connect(net, &QSslSocket::readyRead, this, [this] { read(); });
        connect(net, &QSslSocket::disconnected, this, [this] { halt("共享连接已断开，请关闭窗口后重新打开。"); });
        connect(&timer, &QTimer::timeout, this, [this] { step(); });
        timer.setTimerType(Qt::PreciseTimer);
        timer.start(10);
    }
    bool busy() const { return !currentId.isEmpty() || !queue.isEmpty(); }
    template<class Fn>
    void confirmInterruption(QString title, QString message, QString accept, Fn action) {
        if (confirmation) { confirmation->raise(); return; }
        auto dialog = new QMessageBox(QMessageBox::Warning,title,message,QMessageBox::NoButton,this);
        confirmation = dialog;
        dialog->setTextFormat(Qt::PlainText);
        dialog->setAttribute(Qt::WA_DeleteOnClose);
        auto keep = dialog->addButton("继续传输",QMessageBox::RejectRole);
        auto stop = dialog->addButton(accept,QMessageBox::DestructiveRole);
        stop->setObjectName("danger");
        dialog->setDefaultButton(keep);
        dialog->setEscapeButton(keep);
        connect(dialog,&QMessageBox::finished,this,[this,dialog,stop,action] {
            confirmation = nullptr;
            if (dialog->clickedButton() == stop && !stopped) action();
        });
        dialog->open();
    }
    void closeEvent(QCloseEvent* event) override {
        if (!host && !clipboardOnly && !stopped && busy()) {
            event->ignore();
            confirmInterruption("关闭文件传输？","当前传输将中断。关闭窗口不会关闭剪贴板共享。","关闭窗口",[this] {
                halt("已结束共享");
                close();
            });
            return;
        }
        halt("已结束共享");
        QWidget::closeEvent(event);
    }
    void halt(QString reason) {
        if (stopped) return;
        stopped = true; authorized = false; timer.stop();
        if (confirmation) confirmation->reject();
        if (job && !sending) job->preserve();
        stopRows("已中断");
        queue.clear(); job.reset(); clipIn.clear(); clipOut.clear();
        if (net) net->abort();
        if (host) { hide(); deleteLater(); }
        else {
            status->setText(reason); browser->setEnabled(false);
            local.list->setHint("共享已结束"); remote.list->setHint("共享已结束");
            detail->setFullText("共享已结束");
            for (auto b : {pause,resume,cancel,copyReceived}) b->setEnabled(false);
            speed->setEnabled(false);
        }
    }

    bool atTop(const Pane& pane) const { return root == Computer && pane.path.isEmpty(); }
    void navigate(bool other, QString path, bool remember = true) {
        auto& pane = other ? remote : local;
        if (busy() || !safePath(path) || pane.path == path) return;
        if (remember) {
            if (pane.history.size() >= 100) pane.history.removeFirst();
            pane.history.append(pane.path);
        }
        pane.path = path; refresh(other);
    }
    void updateButtons() {
        for (auto p : {&local,&remote}) {
            if (!p->list || !p->send) continue;
            p->send->setEnabled(!busy() && !atTop(*p) && !atTop(p == &local ? remote : local)
                && !p->list->selectedItems().isEmpty());
        }
    }
    void setupBrowser() {
        auto row = new QHBoxLayout(browser);
        row->setContentsMargins(0,0,0,0); row->setSpacing(16);
        auto makePane = [&](Pane& pane, bool other) {
            auto col = new QVBoxLayout; col->setSpacing(12);
            row->addLayout(col,1);
            auto top = new QHBoxLayout;
            col->addLayout(top);
            auto name = new ElidedLabel(other ? "远程电脑" : QHostInfo::localHostName());
            name->setObjectName("heading");
            auto badge = label(other ? "远端" : "本机");
            badge->setObjectName(other ? "remote" : "badge");
            top->setSpacing(9);
            top->addWidget(badge,0,Qt::AlignVCenter);
            top->addWidget(name,1);
            pane.send = button(top,other ? "← 发送" : "发送 →",[this,other] { selected(other); });
            pane.send->setObjectName("primary"); pane.send->setEnabled(false);
            pane.send->setAccessibleName(other ? "发送到本机" : "发送到远端");
            pane.send->setToolTip(other ? "将所选内容发送到本机当前目录" : "将所选内容发送到远端当前目录");
            if (other) remoteName = name;
            auto card = new QWidget; card->setObjectName("card"); col->addWidget(card,1);
            auto body = new QVBoxLayout(card); body->setContentsMargins(1,1,1,1); body->setSpacing(0);
            auto tools = new QHBoxLayout; tools->setContentsMargins(8,8,10,8); tools->setSpacing(4);
            body->addLayout(tools);
            auto tool = [&](FolderAction action,QString hint,auto fn) {
                auto b = button(tools,"",fn);
                b->setIcon(folderIcon(action)); b->setIconSize(QSize(19,19));
                b->setToolTip(hint); b->setAccessibleName(hint);
                b->setObjectName("tool"); return b;
            };
            pane.back = tool(FolderAction::Back,"返回",[this,other] {
                auto& p = other ? remote : local;
                if (!p.history.isEmpty()) navigate(other,p.history.takeLast(),false);
            });
            pane.up = tool(FolderAction::Up,"上一级",[this,other] {
                navigate(other,parentOf(other ? remote.path : local.path));
            });
            tool(FolderAction::Refresh,"刷新",[this,other] { refresh(other); });
            pane.create = tool(FolderAction::NewFolder,"新建文件夹",[this,other] {
                auto dialog = new QInputDialog(this);
                dialog->setWindowTitle("新建文件夹"); dialog->setLabelText("文件夹名称");
                dialog->setOkButtonText("创建"); dialog->setCancelButtonText("取消");
                dialog->setAttribute(Qt::WA_DeleteOnClose);
                connect(dialog,&QInputDialog::textValueSelected,this,[this,other](QString name) {
                    if (busy() || !authorized || !safeName(name)) { detail->setFullText("名称无效或已有任务正在进行"); return; }
                    const auto path = join(other ? remote.path : local.path,name);
                    if (other) enqueue({{},path,{},true,true});
                    else if (inside(root,path,true).isEmpty()) detail->setFullText("无法创建文件夹");
                    else refresh(false);
                });
                dialog->open();
            });
            pane.title = new Dropdown;
            pane.title->setAccessibleName(other ? "远端目录" : "本机目录");
            pane.title->setMinimumContentsLength(4);
            pane.title->setSizeAdjustPolicy(QComboBox::AdjustToMinimumContentsLengthWithIcon);
            pane.title->setSizePolicy(QSizePolicy::Ignored,QSizePolicy::Preferred);
            tools->addWidget(pane.title,4);
            connect(pane.title,&QComboBox::activated,this,[this,other](int index) {
                navigate(other,(other ? remote : local).title->itemData(index).toString());
            });
            auto list = pane.list = new FileList("等待连接…");
            list->setAccessibleName(other ? "远端文件" : "本机文件");
            list->setHeaderLabels({"       名称","修改日期","类型","大小"});
            list->header()->setSectionResizeMode(0,QHeaderView::Stretch);
            list->header()->setMinimumSectionSize(68);
            list->setColumnWidth(1,140); list->setColumnWidth(2,84); list->setColumnWidth(3,92);
            list->setSelectionMode(QAbstractItemView::ExtendedSelection);
            list->setIconSize(QSize(21,21));
            body->addWidget(list,1);
            auto all = pane.all = new QCheckBox(list->header());
            all->setGeometry(6,6,20,21); all->setToolTip("全选");
            all->setAccessibleName(other ? "全选远端文件" : "全选本机文件");
            connect(all,&QCheckBox::clicked,this,[list](bool checked) {
                if (checked) list->selectAll(); else list->clearSelection();
            });
            connect(list,&QTreeWidget::itemSelectionChanged,this,[this,list,all] {
                QSignalBlocker guard(list);
                const auto rows = list->selectedItems();
                for (int i=0; i<list->topLevelItemCount(); ++i) {
                    auto item = list->topLevelItem(i);
                    if (item->flags().testFlag(Qt::ItemIsUserCheckable))
                        item->setCheckState(0,item->isSelected() ? Qt::Checked : Qt::Unchecked);
                }
                all->setChecked(!rows.isEmpty() && rows.size()==list->topLevelItemCount());
                updateButtons();
            });
            connect(list,&QTreeWidget::itemChanged,this,[](QTreeWidgetItem* item,int column) {
                if (!column && item->flags().testFlag(Qt::ItemIsUserCheckable))
                    item->setSelected(item->checkState(0)==Qt::Checked);
            });
            connect(list,&QTreeWidget::itemActivated,this,[this,other](QTreeWidgetItem* item) {
                if (!item->data(0,Qt::UserRole).toBool()) return;
                navigate(other,join(other ? remote.path : local.path,item->data(0,Qt::UserRole+1).toString()));
            });
            auto copy = new QShortcut(QKeySequence::Copy,list);
            copy->setContext(Qt::WidgetShortcut);
            connect(copy,&QShortcut::activated,this,[this,other] { selected(other,true); });
        };
        makePane(local,false); makePane(remote,true);
        auto paste = new QShortcut(QKeySequence::Paste,browser);
        connect(paste,&QShortcut::activated,this,[this] { pasteSelection(); });
    }
    void pasteSelection() {
        if (busy() || !authorized || clipboardOnly) return;
        if (selection.isEmpty() || selectionSequence != GetClipboardSequenceNumber()) {
            selection.clear();
            uploadUrls(QApplication::clipboard()->mimeData()); return;
        }
        const bool upload = selection.first().upload;
        if (atTop(upload ? remote : local) || !(upload ? remote : local).list->hasFocus()) {
            detail->setFullText("请在另一栏选好目标目录再粘贴"); return;
        }
        while (!selection.isEmpty()) {
            auto t = selection.dequeue();
            t.dest = join(upload ? remote.path : local.path,QFileInfo(t.source).fileName());
            queue.enqueue(t);
        }
        startQueue();
    }
    void dragEnterEvent(QDragEnterEvent* e) override {
        if (authorized && !clipboardOnly && e->mimeData()->hasUrls()) e->acceptProposedAction();
    }
    void dropEvent(QDropEvent* e) override {
        if (!host && authorized && !clipboardOnly) {
            uploadUrls(e->mimeData()); e->setDropAction(Qt::CopyAction); e->accept();
        }
    }
    void uploadUrls(const QMimeData* data) {
        if (host || !authorized || clipboardOnly || busy() || !data) return;
        if (atTop(remote)) { detail->setFullText("请先打开远端的目标目录"); return; }
        const auto urls = data->urls();
        for (const auto& url : urls) {
            if (!url.isLocalFile() || !url.host().isEmpty()) continue;
            QFileInfo info(url.toLocalFile());
            if (!safeName(info.fileName()) || !plain(info.absoluteFilePath())) continue;
            queue.enqueue({info.fileName(),join(remote.path,info.fileName()),info.absolutePath(),true,info.isDir()});
            if (queue.size() >= 10000) break;
        }
        if (queue.isEmpty()) detail->setFullText("请先在资源管理器中复制本机文件或文件夹");
        else startQueue();
    }
    void selected(bool other, bool copyOnly = false) {
        if (busy() || !authorized || clipboardOnly) return;
        selection.clear();
        auto& from = other ? remote : local;
        auto& to = other ? local : remote;
        if (atTop(from) || (!copyOnly && atTop(to))) { detail->setFullText("请先打开文件所在位置和目标目录"); return; }
        for (auto item : from.list->selectedItems()) {
            const auto name = item->data(0,Qt::UserRole+1).toString();
            queue.enqueue({join(from.path,name),join(to.path,name),root,!other,
                item->data(0,Qt::UserRole).toBool(),item->data(0,Qt::UserRole+2).toLongLong()});
        }
        if (queue.isEmpty()) detail->setFullText("请先选择文件或文件夹");
        else if (copyOnly) {
            selection.swap(queue); selectionSequence = GetClipboardSequenceNumber();
            detail->setFullText(QString("已选择 %1 项，在另一栏按 Ctrl+V 开始传输").arg(selection.size()));
        }
        else startQueue();
    }
    void enqueue(Task task) { queue.enqueue(task); startQueue(); }
    void track(Task& t) {
        if (host || t.row) return;
        auto from = t.upload ? (t.base == root ? displayPath(local,t.source) :
            QDir::toNativeSeparators(QDir(t.base).filePath(t.source))) : displayPath(remote,t.source);
        auto to = displayPath(t.upload ? remote : local,t.dest);
        t.row = new QTreeWidgetItem(tasks,{QFileInfo(t.dest).fileName(),"等待中",
            t.folder || t.size<0 ? "--" : displaySize(t.size),from,to,""});
        for (int i : {0,3,4}) t.row->setToolTip(i,Qt::convertFromPlainText(t.row->text(i)));
        auto cell = new QWidget;
        auto line = new QHBoxLayout(cell); line->setContentsMargins(0,0,0,0);
        auto remove = button(line,"取消",[this,row=t.row] {
            if (row->data(0,Qt::UserRole).toBool()) return;
            if (!currentId.isEmpty() && current.row==row) {
                if (job && !sending) job->forget();
                send({{"op","cancel"},{"id",currentId}});
                settle(current,"已取消"); resetJob(); next();
            } else for (int i=0;i<queue.size();++i) {
                if (queue[i].row==row) { auto t=queue.takeAt(i); settle(t,"已取消"); return; }
            }
        });
        remove->setToolTip("取消此项");
        tasks->setItemWidget(t.row,5,cell);
    }
    void settle(Task& t, QString state) {
        if (!t.row) return;
        auto row = t.row; t.row = nullptr;
        row->setText(1,state); row->setToolTip(1,state);
        row->setData(0,Qt::UserRole,true);
        tasks->removeItemWidget(row,5);
        row->setText(5,"—"); clearFinished->setEnabled(true);
    }
    void stopRows(QString reason) {
        settle(current,reason);
        for (auto& t : queue) settle(t,"已取消");
    }
    void pauseTransfer(bool value) {
        if (!job || currentId.isEmpty()) return;
        setPaused(value); send({{"op","pause"},{"value",paused},{"id",currentId}});
    }
    void startQueue() {
        selection.clear();
        for (auto& task : queue) track(task);
        completed = 0; browser->setEnabled(false);
        cancel->setEnabled(true); next();
    }
    bool enumerate(const QString& base, const QString& relative, std::function<bool(const QFileInfo&)> fn) {
        const auto dir = inside(base,relative);
        if (dir.isEmpty() || !QFileInfo(dir).isDir() || !QFileInfo(dir).isReadable()) return false;
        QDirIterator it(dir,QDir::Files | QDir::Dirs | QDir::NoDotAndDotDot | QDir::NoSymLinks);
        int count = 0;
        while (it.hasNext()) {
            auto info = it.nextFileInfo();
            if (!safeName(info.fileName()) || !plain(info.filePath())) continue;
            if (++count > 5000 || !fn(info)) return false;
        }
        return true;
    }
    void addItem(Pane& pane, QString name, bool folder, qint64 length, qint64 modified=0, QString title={}, bool disk=false) {
        QSignalBlocker guard(pane.list);
        QString suffix = QFileInfo(name).suffix().toUpper();
        auto item = new QTreeWidgetItem(pane.list,{title.isEmpty()?name:title,
            modified ? QDateTime::fromMSecsSinceEpoch(modified).toString("yyyy/M/d HH:mm") : "--",
            disk ? "磁盘" : folder ? "文件夹" : suffix.isEmpty() ? "文件" : suffix + " 文件",
            folder ? "--" : displaySize(length)});
        item->setData(0,Qt::UserRole,folder);
        item->setData(0,Qt::UserRole+1,name);
        item->setData(0,Qt::UserRole+2,length);
        item->setIcon(0,style()->standardIcon(disk ? QStyle::SP_DriveHDIcon : folder ? QStyle::SP_DirIcon : QStyle::SP_FileIcon));
        item->setCheckState(0,Qt::Unchecked);
        item->setToolTip(0, Qt::convertFromPlainText(item->text(0) + (modified ? "\n修改日期  " + item->text(1) : "")));
        for (int i=1;i<4;i++) item->setToolTip(i,Qt::convertFromPlainText(item->text(i)));
    }
    QString displayPath(const Pane& pane, QString path) {
        if (path.isEmpty()) return "此电脑";
        for (const auto& place : pane.places) {
            if (place.key == path.section('/',0,0)) {
                const auto tail = path.mid(place.key.size()+1);
                return QDir::toNativeSeparators(place.disk ? place.key + ":/" + tail :
                    place.title + (tail.isEmpty() ? "" : "/" + tail));
            }
        }
        return QDir::toNativeSeparators(path);
    }
    void addressBar(Pane& pane) {
        pane.title->clear();
        pane.title->addItem("此电脑",QString());
        for (const auto& place : pane.places) pane.title->addItem(place.title,place.key);
        QString path = pane.path;
        while (!path.isEmpty()) {
            if (pane.title->findData(path)<0) pane.title->addItem(displayPath(pane,path),path);
            path = parentOf(path);
        }
        pane.title->setCurrentIndex(qMax(0,pane.title->findData(pane.path)));
        pane.title->setToolTip(Qt::convertFromPlainText(displayPath(pane,pane.path)));
        pane.up->setEnabled(!pane.path.isEmpty());
        pane.back->setEnabled(!pane.history.isEmpty());
        pane.create->setEnabled(!atTop(pane));
    }
    void refresh(bool other) {
        auto& pane = other ? remote : local;
        pane.list->clear(); pane.all->setChecked(false); updateButtons();
        pane.list->setHint(other ? "正在读取远端目录…" : "此目录为空");
        if (atTop(pane)) pane.places.clear();
        if (other) {
            listId = uid();
            send({{"op","list"},{"path",pane.path},{"id",listId}});
        } else if (atTop(pane)) {
            pane.places = locations();
            for (const auto& place : std::as_const(pane.places))
                addItem(pane,place.key,true,0,place.disk ? 0 : QFileInfo(place.path).lastModified().toMSecsSinceEpoch(),place.title,place.disk);
        } else if (!enumerate(root,pane.path,[&](const QFileInfo& info) {
            addItem(pane,info.fileName(),info.isDir(),info.size(),info.lastModified().toMSecsSinceEpoch()); return true;
        })) {
            pane.list->setHint("无法读取目录，请刷新或返回上一级。");
            detail->setFullText("无法完整列出本地目录，单层最多 5000 项");
        }
        addressBar(pane);
    }
    void authorize() {
        if (!host || stopped || authorized) return;
        send({{"op","allow"},{"channel",clipboardOnly ? "clipboard" : "files"},
              {"computer",QHostInfo::localHostName()}});
        activate();
    }
    void activate() {
        if (stopped) return;
        authorized = true; sequence = GetClipboardSequenceNumber();
        if (host || clipboardOnly) return;
        status->setText("已连接");
        send({{"op","speed"},{"index",speed->currentIndex()}});
        browser->setEnabled(true);
        refresh(false); refresh(true);
    }

    void send(QJsonObject packet) {
        if (stopped || !net || !net->isEncrypted()) return;
        packet["seq"] = ++serial;
        auto bytes = QJsonDocument(packet).toJson(QJsonDocument::Compact) + '\n';
        if (bytes.size() > Frame || net->bytesToWrite() + net->encryptedBytesToWrite() > 8 * MiB ||
            net->write(bytes) != bytes.size()) halt("连接拥堵或消息过大，请重新连接。");
    }
    void read() {
        while (!stopped && net && net->bytesAvailable()) {
            incoming += net->read(Frame - incoming.size());
            int end;
            while (!stopped && (end = incoming.indexOf('\n')) >= 0) {
                const auto packet = QJsonDocument::fromJson(incoming.left(end)).object();
                incoming.remove(0,end+1);
                if (packet["seq"].toInteger() != ++received || !handle(packet)) {
                    halt("共享协议不匹配，请更新两端完整程序。"); return;
                }
                lastSeen = clock.elapsed();
            }
            if (incoming.size() >= Frame) { halt("消息超出大小限制。"); return; }
        }
    }
    void setPaused(bool value) {
        paused = value;
        pause->setEnabled(job && !paused); resume->setEnabled(job && paused);
        if (current.row) current.row->setText(1,paused ? "已暂停" : "传输中");
    }
    void resetJob() {
        currentId.clear(); job.reset(); streaming = checking = sending = false; setPaused(false);
        expectedPrefix.clear();
        pause->setEnabled(false); cancel->setEnabled(false);
    }
    void fail(QString reason, bool notify = true) {
        if (job && !sending) job->forget();
        if (notify && !currentId.isEmpty()) send({{"op","cancel"},{"id",currentId}});
        stopRows(reason);
        queue.clear(); resetJob(); detail->setFullText(reason);
        progress->setValue(0);
        if (!host && authorized) {
            browser->setEnabled(true);
            refresh(false); refresh(true);
        }
    }
    void finish() {
        settle(current,"已完成");
        resetJob(); ++completed; progress->setValue(1000);
        if (host) detail->setFullText(QString("已完成 %1 项").arg(completed));
        else next();
    }
    void next() {
        if (stopped || !authorized) return;
        if (queue.isEmpty()) {
            browser->setEnabled(true);
            detail->setFullText(QString("已完成 %1 项 · 同名文件自动重命名").arg(completed));
            refresh(false); refresh(true); return;
        }
        current = queue.dequeue();
        track(current); current.row->setText(1,"准备中");
        currentId = uid(); cancel->setEnabled(true);
        const auto& t = current;
        detail->setFullText("正在准备  " + t.dest);
        if (!safePath(t.source) || !safePath(t.dest) || t.dest.isEmpty() || completed + queue.size() >= 10000) {
            fail("无效路径或批次超过 10000 项"); return;
        }
        if (t.folder) {
            if (t.upload) {
                if (!t.source.isEmpty() && !enumerate(t.base,t.source,[&](const QFileInfo& f) {
                    queue.enqueue({join(t.source,f.fileName()),join(t.dest,f.fileName()),t.base,true,f.isDir(),f.size()});
                    track(queue.last());
                    return queue.size() < 10000;
                })) { fail("无法读取整个文件夹，请检查权限和项目数量"); return; }
                send({{"op","mkdir"},{"id",currentId},{"path",t.dest}});
            } else {
                if (inside(root,t.dest,true).isEmpty()) { fail("无法创建本地目录"); return; }
                send({{"op","list"},{"id",currentId},{"path",t.source}});
            }
        } else if (t.upload) beginSend(t.base,t.source,t.dest);
        else send({{"op","get"},{"id",currentId},{"path",t.source}});
    }
    void beginSend(QString base, QString source, QString dest) {
        job = std::make_unique<FileJob>();
        if (!job->openSource(base,source)) { fail("无法读取文件，请检查权限和路径"); return; }
        sending = true;
        send({{"op","offer"},{"id",currentId},{"path",dest},{"size",job->size}});
    }
    bool list(const QString& path, const QString& id) {
        QJsonArray entries;
        auto flush = [&] {
            send({{"op","entries"},{"id",id},{"items",entries}}); entries = {};
        };
        bool ok = true;
        if (root == Computer && path.isEmpty()) {
            for (const auto& place : locations()) {
                entries.append(QJsonObject{{"name",place.key},{"dir",true},{"disk",place.disk},
                    {"title",place.title},{"modified",place.disk ? 0 : QFileInfo(place.path).lastModified().toMSecsSinceEpoch()}});
            }
        } else ok = enumerate(root,path,[&](const QFileInfo& info) {
            entries.append(QJsonObject{{"name",info.fileName()},{"dir",info.isDir()},{"size",info.size()},{"modified",info.lastModified().toMSecsSinceEpoch()}});
            if (entries.size() >= 32) flush();
            return !stopped;
        });
        if (!entries.isEmpty()) flush();
        send({{"op",ok ? "listed" : "cancel"},{"id",id}});
        return true;
    }
    bool handle(const QJsonObject& p) {
        const auto op = p["op"].toString();
        if (op == "ping") return authorized;
        if (!authorized) {
            if (host || op != "allow" || p["channel"] != QJsonValue(clipboardOnly ? "clipboard" : "files")) return false;
            if (!clipboardOnly) remoteName->setFullText(p["computer"].toString("远程电脑").left(64));
            activate(); return true;
        }
        if (clipboardOnly) return (op == "clip" || op == "piece") && receiveClip(p);
        if (op == "clip" || op == "piece") return false;
        if (op == "speed" && host) {
            int index = p["index"].toInt(-1);
            if (index < 0 || index > 3) return false;
            speed->setCurrentIndex(index); return true;
        }
        const QString id = p["id"].toString(), path = p["path"].toString();
        if (id.size() != 36 || QUuid(id).isNull()) return false;
        if (host && op == "list") return p["path"].isString() && safePath(path) && list(path,id);
        if (!host && id == listId && (op == "cancel" || op == "listed")) {
            remote.list->setHint(op == "cancel" ? "无法读取目录，请刷新或返回上一级。" : "此目录为空");
            if (op == "cancel") detail->setFullText("无法完整读取远程目录，单层最多 5000 项");
            listId.clear(); addressBar(remote); updateButtons(); return true;
        }
        if (!host && op == "entries") {
            if (id != listId && id != currentId) return true;
            for (const auto& value : p["items"].toArray()) {
                const auto item = value.toObject();
                const auto name = item["name"].toString();
                if (!safeName(name)) return false;
                if (id == listId) {
                    if (remote.list->topLevelItemCount() >= 5000) return false;
                    const bool disk = atTop(remote) && item["disk"].toBool();
                    const auto title = atTop(remote) ? item["title"].toString().left(128) : QString();
                    if (atTop(remote)) {
                        if (title.isEmpty() || !item["dir"].toBool() || remote.places.size() >= 32) return false;
                        remote.places.append({name,title,{},disk});
                    }
                    addItem(remote,name,item["dir"].toBool(),item["size"].toInteger(),
                        item["modified"].toInteger(),title,disk);
                } else {
                    if (!current.folder || current.upload || queue.size() >= 10000) return false;
                    queue.enqueue({join(current.source,name),join(current.dest,name),root,false,item["dir"].toBool(),item["size"].toInteger()});
                    track(queue.last());
                }
            }
            return true;
        }
        if (host && (op == "mkdir" || op == "get" || op == "offer")) {
            if (busy() || path.isEmpty() || !safePath(path)) return false;
            currentId = id;
            current = {path,path,root,op == "offer",op == "mkdir"};
            if (op == "mkdir") {
                if (inside(root,path,true).isEmpty()) fail("无法创建目录");
                else { send({{"op","done"},{"id",id}}); finish(); }
                return true;
            }
            if (op == "get") { beginSend(root,path,{}); return true; }
        }
        if (id != currentId) return true; // cancelled or superseded
        if (op == "cancel") { fail("对方取消了任务，或无法读写文件",false); return true; }
        if (op == "pause") { setPaused(p["value"].toBool()); return true; }
        if (!host && current.folder && op == (current.upload ? "done" : "listed")) { finish(); return true; }
        if (op == "offer" && !job && !current.folder && host == current.upload) {
            job = std::make_unique<FileJob>();
            if (!job->openTarget(root,current.dest,p["size"].toInteger(-1),net->peerCertificate().digest(QCryptographicHash::Sha256))) {
                fail("无法写入文件，请检查权限和可用空间"); return true;
            }
            checking = true;
            startProgress(); return true;
        }
        if (!job) return false;
        if (op == "ready" && sending && !streaming && !checking && !job->offset) {
            job->prefix = p["offset"].toInteger(-1);
            if (job->prefix < 0 || job->prefix > job->size) return false;
            expectedPrefix = p["sha"].toString();
            checking = true; startProgress(); return true;
        }
        if (checking) return false;
        if (op == "restart" && !sending) return job->restart();
        if (op == "data" && !sending) {
            if (!job->append(decode(p["data"]))) fail("文件数据不完整或磁盘空间不足");
            return true;
        }
        if (op == "end" && !sending) {
            const auto file = job->finish(p["sha"].toString());
            if (file.isEmpty()) fail("文件校验或保存失败");
            else {
                lastReceived = file;
                copyReceived->setEnabled(true);
                copyReceived->setToolTip(QDir::toNativeSeparators(file));
                send({{"op","done"},{"id",id}}); finish();
            }
            return true;
        }
        if (op == "done" && sending && !streaming && job->offset == job->size) { finish(); return true; }
        return false;
    }
    void startProgress() {
        if (current.row) current.row->setText(2,displaySize(job->size));
        setPaused(false); cancel->setEnabled(true);
        progressClock.restart(); lastProgress = -500; nextWrite = 0;
        progress->setValue(0);
    }
    void updateProgress() {
        if (!job || !progressClock.isValid()) return;
        auto ms = progressClock.elapsed();
        if (ms - lastProgress < 250) return;
        lastProgress = ms;
        auto rate = job->offset * 1000 / qMax<qint64>(1,ms);
        progress->setValue(job->size ? int(job->offset * 1000 / job->size) : 0);
        if (current.row) current.row->setText(1,paused ? "已暂停" : checking ? "检查续传" :
            QString("%1% · %2/s").arg(progress->value()/10).arg(displaySize(rate)));
        detail->setFullText(QString("%1 %2  ·  %3 / %4  ·  %5/s  ·  剩余 %6  ·  排队 %7")
            .arg(paused ? "已暂停" : checking ? "检查续传进度" : sending ? "发送" : "接收",QFileInfo(current.dest).fileName(),
                 displaySize(job->offset),displaySize(job->size),displaySize(rate),
                 rate ? QString("%1 秒").arg((job->size-job->offset)/rate) : QString("计算中"))
            .arg(queue.size()));
    }

    void scanClipboard() {
        auto number = GetClipboardSequenceNumber();
        if ((number == sequence && !retryClipboard) || !number) return;
        if (GetOpenClipboardWindow() != nullptr) { retryClipboard = true; return; }
        retryClipboard = false;
        sequence = number;
        clipOut.clear();
        auto board = QApplication::clipboard();
        if (board->ownsClipboard()) return;
        prepareClip(board->mimeData());
    }
    void prepareClip(const QMimeData* mime) {
        if (!clipboardOnly || !authorized || !mime || mime->hasUrls() || mime->hasFormat("application/x-llremote-origin")) return;
        QString type;
        if (mime->hasImage()) {
            auto img = qvariant_cast<QImage>(mime->imageData());
            if (img.isNull() || qint64(img.width())*img.height() > 24 * MiB) return;
            QBuffer buf(&clipOut);
            buf.open(QIODevice::WriteOnly);
            if (!img.save(&buf,"PNG") || clipOut.size() > ImageLimit) clipOut.clear();
            type = "png";
        } else if (mime->hasText()) {
            clipOut = mime->text().toUtf8();
            if (clipOut.size() > TextLimit) clipOut.clear();
            type = "text";
        } else return;
        if (clipOut.isEmpty()) return;
        clipOffset = 0;
        send({{"op","clip"},{"type",type},{"size",clipOut.size()}});
    }
    bool receiveClip(const QJsonObject& p) {
        if (p["op"] == QJsonValue("clip")) {
            clipIn.clear(); clipType = p["type"].toString(); clipSize = p["size"].toInteger();
            incomingSequence = sequence;
            return clipSize > 0 && ((clipType == "text" && clipSize <= TextLimit)
                || (clipType == "png" && clipSize <= ImageLimit));
        }
        auto part = decode(p["data"]);
        if (part.isEmpty() || part.size() > Chunk || clipIn.size() + part.size() > clipSize) return false;
        clipIn += part;
        if (clipIn.size() != clipSize) return true;
        clipSize = 0;
        auto data = std::exchange(clipIn,QByteArray());
        if (incomingSequence != GetClipboardSequenceNumber()) return true;
        auto mime = std::make_unique<QMimeData>();
        if (clipType == "text") {
            if (!data.isValidUtf8() || data.contains('\0')) return false;
            mime->setText(QString::fromUtf8(data));
        } else {
            const auto image = imageFromPng(data);
            if (image.isNull()) return false;
            mime->setImageData(image);
        }
        mime->setData("application/x-llremote-origin","1");
        QApplication::clipboard()->setMimeData(mime.release());
        sequence = GetClipboardSequenceNumber();
        return true;
    }
    void step() {
        const auto now = clock.elapsed();
        if (now - lastSeen > 20000) {
            halt("连接超时，请重新打开文件传输。"); return;
        }
        if (!net || !net->isEncrypted()) return;
        if (authorized && now - lastPing > 3000) { lastPing = now; send({{"op","ping"}}); }
        if (!authorized || stopped) return;
        if (clipboardOnly && now >= nextScan) { nextScan = now + 70; scanClipboard(); }
        updateProgress();
        if (job && checking && !paused) {
            if (!job->readPrefix()) { fail("无法读取续传数据，请重新传输"); return; }
            if (job->offset == job->prefix) {
                checking = false;
                const auto digest = QString::fromLatin1(job->hash.result().toHex());
                if (sending) {
                    if (expectedPrefix != digest) {
                        if (!job->restart()) { fail("源文件无法重新读取"); return; }
                        send({{"op","restart"},{"id",currentId}});
                    }
                    streaming = true;
                } else {
                    send({{"op","ready"},{"id",currentId},{"offset",job->offset},{"sha",digest}});
                }
            }
        }
        for (int n=0; n<12 && !stopped && net && net->bytesToWrite()+net->encryptedBytesToWrite() < 384*1024; ++n) {
            if (!clipOut.isEmpty()) {
                auto part = clipOut.mid(clipOffset,Chunk);
                clipOffset += part.size();
                send({{"op","piece"},{"data",encode(part)}});
                if (clipOffset >= clipOut.size()) {
                    clipOut.clear();
                }
                continue;
            }
            if (!job || !sending || !streaming || paused || nextWrite > now*1000) break;
            if (job->offset == job->size) {
                streaming = false;
                send({{"op","end"},{"id",currentId},{"sha",QString::fromLatin1(job->hash.result().toHex())}});
                break;
            }
            const auto bytes = job->input.read(qMin<qint64>(Chunk,job->size-job->offset));
            if (bytes.isEmpty()) { fail("源文件读取失败"); break; }
            job->offset += bytes.size(); job->hash.addData(bytes);
            static constexpr qint64 rates[] = {1,4,10,0};
            const auto rate = rates[speed->currentIndex()];
            if (rate) nextWrite = qMax(nextWrite,now*1000-10000) + bytes.size()*1000000 / (rate*MiB);
            send({{"op","data"},{"id",currentId},{"data",encode(bytes)}});
        }
    }
};
}

void accept(QSslSocket* socket, bool clipboard) {
    auto window = new SharingWindow(socket,true,clipboard);
    window->authorize();
}

int runClient() {
    const auto config = QJsonDocument::fromJson(QByteArray::fromBase64(qgetenv("LLREMOTE_SHARE_CONFIG"))).object();
    const auto pin = QSslCertificate(decode(config["certificate"]),QSsl::Der);
    const auto parent = OpenProcess(SYNCHRONIZE,FALSE,qgetenv("LLREMOTE_SHARE_PARENT").toUInt());
    if (!parent || pin.isNull() || config["address"].toString().isEmpty()) return 2;
    QSslSocket socket;
    socket.setProxy(QNetworkProxy::NoProxy);
    socket.setReadBufferSize(Frame);
    auto ssl = IdentityManager::get()->getSslConfig();
    ssl.setProtocol(QSsl::TlsV1_2OrLater); ssl.setPeerVerifyMode(QSslSocket::VerifyPeer);
    ssl.setCaCertificates({pin});
    const auto curve = QSslEllipticCurve::fromShortName("prime256v1");
    if (curve.isValid()) ssl.setEllipticCurves({curve});
    socket.setSslConfiguration(ssl);
    const bool clipboard = config["clipboard"].toBool();
    auto window = new SharingWindow(&socket,false,clipboard);
    QObject::connect(&socket,qOverload<const QList<QSslError>&>(&QSslSocket::sslErrors),window,[&](const QList<QSslError>& errors) {
        if (socket.peerCertificate().toDer() == pin.toDer()) socket.ignoreSslErrors(errors);
    });
    QObject::connect(&socket,&QSslSocket::encrypted,window,[&] {
        if (socket.peerCertificate().toDer() != pin.toDer()) { window->halt("主机身份不匹配"); return; }
        QJsonObject hello{{"op","share"},{"channel",clipboard ? "clipboard" : "files"},{"version",1},{"seq",0},{"host",config["host"]},{"session",config["session"]}};
        socket.write(QJsonDocument(hello).toJson(QJsonDocument::Compact) + '\n');
    });
    QObject::connect(&socket,&QSslSocket::errorOccurred,window,[&](QAbstractSocket::SocketError) {
        window->halt("无法建立共享连接，请确认只有一条远控串流，稍后重试。");
    });
    QTimer life;
    const auto input = GetStdHandle(STD_INPUT_HANDLE);
    QObject::connect(&life,&QTimer::timeout,window,[=] {
        if (clipboard && window->stopped) { QApplication::quit(); return; }
        DWORD available = 0;
        if (WaitForSingleObject(parent,0) != WAIT_TIMEOUT || !PeekNamedPipe(input,nullptr,0,nullptr,&available,nullptr)) {
            window->halt("已结束共享"); window->close(); QApplication::quit(); return;
        }
        if (available) {
            char bytes[64]; DWORD count = 0;
            if (!ReadFile(input,bytes,qMin<DWORD>(available,64),&count,nullptr) || QByteArray(bytes,count).contains("close")) {
                window->halt("已结束共享"); window->close(); QApplication::quit(); return;
            }
            if (clipboard) return;
            window->showNormal(); window->raise(); window->activateWindow();
        }
    });
    life.start(100);
    if (!clipboard) window->show();
    socket.connectToHostEncrypted(config["address"].toString(),quint16(config["port"].toInt()));
    auto result = QApplication::exec();
    delete window;
    CloseHandle(parent);
    return result;
}
}
