#pragma once
#include <QObject>
#include <QElapsedTimer>
#include <QQueue>
#include <QTimer>
#include <QPointer>
#include <QPersistentModelIndex>
#include <QQmlApplicationEngine>
#include <QQmlComponent>
#include <QSharedPointer>
#include <QVector>
#include <QQuickItemGrabResult>
namespace hics {
class FolderModelShim;
void watch_shutdown(QQmlApplicationEngine& engine, qint32 fd);
void load_ui(QQmlApplicationEngine& engine);

/// Text the window published to assistive technology through `AnnounceBridge`, kept so
/// a probe can ask what AT was told instead of what QML intended to say (spec 21 §3.6).
class AnnounceBridge : public QObject {
    Q_OBJECT
    Q_PROPERTY(QStringList spokenTexts READ spokenTexts NOTIFY spokenChanged)
    Q_PROPERTY(QList<bool> spokenAssertive READ spokenAssertive NOTIFY spokenChanged)
public:
    explicit AnnounceBridge(QObject* parent = nullptr);
    /// Remember one published message for a probe reading it later.
    void record(const QString& text, bool assertive) {
        m_texts.append(text);
        m_assertive.append(assertive);
        emit spokenChanged();
    }
    QStringList spokenTexts() const { return m_texts; }
    QList<bool> spokenAssertive() const { return m_assertive; }
signals:
    void spokenChanged();
public slots:
    /// One publication, in the order AT received them.
    Q_INVOKABLE bool navigationSpeechEnabled() const;
    Q_INVOKABLE void nativeAnnounce(const QString& text, bool assertive);
    /// Install this recorder as the window's speaker property (the QML extension object).
    Q_INVOKABLE void extendQmlObject(QObject* object, const QString& extensionName);
    /// Speak one message: publish it to AT and remember it for a probe.
    Q_INVOKABLE void announce(const QString& text, bool assertive);
private slots:
    void deliverNextAnnouncement();
private:
    QStringList m_texts;
    QList<bool> m_assertive;
    QQueue<QString> m_pendingPolite;
    QTimer m_deliveryTimer;
    QElapsedTimer m_lastDelivery;
};

/// Shell integration for explicit, user-requested terminal/window routes.
class ShellBridge : public QObject {
    Q_OBJECT
public:
    explicit ShellBridge(QObject* parent = nullptr) : QObject(parent) {}
    Q_INVOKABLE QQmlComponent* terminalPanel();
    Q_INVOKABLE QString startTerminalLink();
    Q_INVOKABLE void stopTerminalLink();
    Q_INVOKABLE bool followFolder(const QString& path);
    Q_SIGNAL void terminalPromptPath(const QString& path);
    Q_SIGNAL void terminalLocation(const QString& uri);
    Q_SIGNAL void terminalLinkFailed();
    Q_SIGNAL void terminalLinkReady();
    Q_INVOKABLE bool showInTerminal(const QString& directory);
    Q_INVOKABLE bool openWorkspace(const QString& name);
    Q_INVOKABLE bool openNewWindow(const QString& uri);
    Q_INVOKABLE bool openSpatialFolder(const QString& uri);
    Q_INVOKABLE int restoreExtraWindows();
    Q_INVOKABLE bool spatialStartup() const;
private:
    QPointer<QQmlComponent> m_terminalPanel;
    QPointer<QObject> m_link;
};

/// One published row, as the accessibility bridge exposes it (probe reading only).
struct SmokeProbeAccess {
    struct AccessibleRow { QString name; QString description; bool focused; bool selected; };
};

/// The platform's double-click interval, which spec 13 §3.2 forbids inventing. QML reads
/// it as `hicsStyleHints.mouseDoubleClickInterval`, so the single-click opening waits the
/// same interval the double-click recognizer uses.
class StyleHints : public QObject {
    Q_OBJECT
    Q_PROPERTY(int mouseDoubleClickInterval READ mouseDoubleClickInterval CONSTANT)
public:
    explicit StyleHints(QObject* parent = nullptr) : QObject(parent) {}
    int mouseDoubleClickInterval() const;
};

bool roots_ready(const QQmlApplicationEngine& engine);
int run_gui_test(QQmlApplicationEngine& engine, const QString& output, int expected);
class SmokeProbe : public QObject {
    Q_OBJECT
    friend struct SmokeProbeAccess;
public:
    SmokeProbe(QQmlApplicationEngine& engine, QString output, int expected);
public slots:
    void check();
    void measureCopySignal();
    void watch_applied();
    void timed_out();
    void cancel_reentrant_typeahead();
    void properties_closed();
    void properties_scrolled();
    /// The probe opened a modal through its own entry point; the modal reports its own
    /// opening and whether it focuses its first control.
    void a11yDialogOpened(bool focusInside);
    /// How many times the window asked the activation worker to open a row
    /// (REQ-SEL-002/003: a click that must not open is counted, not assumed).
    void click_activated(int row);
    /// Whether an activation is still in flight.
    bool activating() const;
private:
    QQmlApplicationEngine& m_engine;
    QString m_output;
    int m_expected;
    bool m_connected = false;
    int m_refreshStage = 0;
    int m_refreshResets = 0;
    int m_watchApplied = 0;
    int m_watchExpected = 0;
    QString m_refreshCursor;
    QString m_refreshAnchor;
    qreal m_refreshOffset = 0;
    QPersistentModelIndex m_refreshIndex;
    QSharedPointer<QQuickItemGrabResult> m_refreshGrab;
    int m_journalFailureStage = 0;
    int m_recoveryStage = 0;
    int m_warningStage = 0;
    QSharedPointer<QQuickItemGrabResult> m_warningGrab;
    QSharedPointer<QQuickItemGrabResult> m_recoveryGrab;
    QSharedPointer<QQuickItemGrabResult> m_journalFailureGrab;
    int m_namespaceResets = 0;
    int m_namespaceResetBaseline = 0;
    QPersistentModelIndex m_namespaceIndex;
    int m_renameStage = 0;
    int m_renameGuardStage = 0;
    int m_copyGuardStage = 0;
    int m_transferFigureStage = 0;
    int m_restoreReportStage = 0;
    int m_blobStage = 0;
    int m_menuShotStage = 0;
    int m_trashStage = 0;
    int m_moveStage = 0;
    bool m_movePickerSeeded = false;
    bool m_languageChecked = false;
    bool m_rtlChecked = false;
    bool m_truncateChecked = false;
    int m_filterStage = 0;
    bool m_quickViewChecked = false;
    int m_quickViewStage = 0;
    QSharedPointer<QQuickItemGrabResult> m_quickViewGrab;
    bool m_viewStateChecked = false;
    bool m_captionChecked = false;
    bool m_keysChecked = false;
    int m_speechStage = 0;
    qsizetype m_speechStart = 0;
    int m_a11yStage = 0;
    int m_a11yRetries = 0;
    /// REQ-A11Y-012: the first decorative element still announced to AT, empty when the
    /// visible rows publish none.
    QString m_a11yDecorationLeak;
    /// REQ-A11Y-011: the container role the tree mode publishes, read once the tree has
    /// its container and before the view goes back to Details.
    QString m_a11yTreeRole;
    /// Whether the tree's container has been read in this run (REQ-A11Y-011).
    bool m_a11yTreeChecked = false;
    /// Whether the icon grid's container has been read in this run (REQ-A11Y-011).
    bool m_a11yGridChecked = false;
    /// Whether the modal stage has already opened and checked the dialog; the next pass
    /// then proves the focus came back.
    bool m_a11yModalChecked = false;
    /// 0 = not opened yet, 1 = open and waiting for its report, 2 = reported.
    int m_a11yModalSignalState = 0;
    QMetaObject::Connection m_a11yModalConnection;
    /// How many times the open dialog has reported; a report is consumed by the stage.
    int m_a11yModalReports = 0;
    /// Frames waited for the dialog's enter transition before it is read.
    int m_a11yTransitionRetries = 0;
    bool m_a11yModalFocused = false;
    /// The copy->paste route: whether the Paste button was pressed for the probe.
    bool m_a11yPastePressed = false;
    bool m_a11yDestinationRequested = false;
    /// The `modeReady` connection is made once, when the icon grid is first switched to.
    bool m_a11yGridSignalsConnected = false;
    /// How many messages the recorder held before the current milestone batch, so each
    /// check reads only what this batch spoke.
    int m_a11yBaseline = 0;
    /// The copy->paste route was started and its Paste button already pressed.
    bool m_a11yRealPasteStarted = false;
    /// The one bridge the window publishes through (`AnnounceBridge` in QML, connected to
    /// the native recorder). Empty when the window has none.
    QPointer<QObject> m_announceBridge;
    /// Copy job milestones actually spoken this run: the start, the completion and the
    /// intermediate percentages (REQ-A11Y-025/027/028).
    struct A11yProgress {
        int starts = 0;
        int finishes = 0;
        int intermediates = 0;
    };
    A11yProgress m_a11yProgress;
    void checkAccessibility();
    void startA11yCopyProgress();
    void finishA11y();
    int accessibilityTreeState();
    /// What QML last cleared the modal's announcement baseline at; the probe compares the
    /// recorder's list from there.
    bool hasSpokenContaining(const QString& text);
    /// The name the modal is published with, empty when it is not a named Dialog.
    QString modalDialogTreeState();
    /// Every published row of the view, in AT order.
    QVector<SmokeProbeAccess::AccessibleRow> accessibilityRows();
    int a11yProgressState();
    int a11yErrorState();
    bool m_globalViewChecked = false;
    bool m_headerChecked = false;
    bool m_columnwChecked = false;
    bool m_treeChecked = false;
    bool m_splitChecked = false;
    bool m_sparseChecked = false;
    bool m_malformedChecked = false;
    bool m_escapeChecked = false;
    /// REQ-VIEW-114 / REQ-A11Y-033/034/037/038 / REQ-KBD-009/010/046 focus-case audit.
    bool m_uiAuditDone = false;
    int m_uiAuditStage = 0;
    int m_uiAuditRetries = 0;
    QString m_uiAuditExpectedSize;
    bool m_modalFocusDone = false;
    bool m_viewKeepDone = false;
    bool m_galleryDone = false;
    bool m_mimeDone = false;
    bool m_columnsStressDone = false;
    bool m_treeCopyDone = false;
    /// REQ-SEL-036/037/038: the rubber-band pointer probe.
    bool m_bandDone = false;
    int m_bandStage = 0;
    bool m_bandPressed = false;
    /// How far through the stage-3 drag the probe is: one pointer sample per tick.
    int m_bandDragStep = 0;
    QElapsedTimer m_copySignalClock;
    qint64 m_copySignalGap = 0;
    int m_copySignalCount = 0;
    QVector<qint64> m_copyWindow;
    qsizetype m_copyPeak = 0;
    QElapsedTimer m_copyWindowClock;
    QElapsedTimer m_bandDeadline;
    QSharedPointer<QQuickItemGrabResult> m_bandGrab;
    bool m_columnsDone = false;
    int m_columnsStage = 0;
    bool m_viewModesDone = false;
    int m_viewModesStage = 0;
    int m_viewModesRetries = 0;
    int m_columnsRow = -1;
    int m_columnsShown = 0;
    int m_headerPrimary = -1;
    int m_headerRow = -1;
    QVariant m_headerIdentity;
    QString m_columnsSources;
    QPointer<QObject> m_firstColumnModel;
    QPointer<QObject> m_columnsCachedModel;
    QSharedPointer<QQuickItemGrabResult> m_columnsGrab;
    bool m_treeRealDone = false;
    QSharedPointer<QQuickItemGrabResult> m_treeRealGrab;
    int m_treeRealStage = 0;
    int m_treeRealBefore = 0;
    int m_treeRealRetries = 0;
    int m_viewKeepStage = 0;
    int m_viewKeepSelected = 0;
    int m_viewKeepCursor = 0;
    int m_viewKeepCount = 0;
    int m_modalFocusStage = 0;
    bool m_focusChecked = false;
    int m_focusRowStage = 0;
    int m_escapeStage = 0;
    int m_splitStage = 0;
    int m_splitRetries = 0;
    int m_splitBefore = 0;
    int m_treeStage = 0;
    int m_treeBaseline = 0;
    int m_headerStage = 0;
    int m_headerRetries = 0;
    int m_globalViewStage = 0;
    int m_globalViewRetries = 0;
    bool m_globalViewOwn = false;
    bool m_globalViewOriginal = false;
    int m_keysStage = 0;
    int m_keysRetries = 0;
    int m_captionRetries = 0;
    int m_viewStateStage = 0;
    int m_viewStateRetries = 0;
    QString m_viewStateHome;
    int m_filterBaseline = 0;
    int m_languageRetries = 0;
    int m_moveRetries = 0;
    int m_panelStage = 0;
    QTimer* m_panelTimer = nullptr;
    int m_panelRetries = 0;
    int m_trashRetries = 0;
    int m_menuRetries = 0;
    QSharedPointer<QQuickItemGrabResult> m_menuGrab;
    QSharedPointer<QQuickItemGrabResult> m_blobGrab;
    bool m_restoreReportRetried = false;
    QString m_copyGuardSources;
    int m_rawRenameStage = 0;
    bool m_renameFrameReady = false;
    bool m_renameDraftReady = false;
    QSharedPointer<QQuickItemGrabResult> m_renameGrab;
    int m_mkdirStage = 0;
    bool m_mkdirDraftReady = false;
    QSharedPointer<QQuickItemGrabResult> m_mkdirGrab;
    int m_navigationStage = 0;
    bool m_navigationInitialBack = false;
    int m_focusStage = 0;
    QSharedPointer<QQuickItemGrabResult> m_focusGrab;
    int m_backspaceStage = 0;
    int m_viewStage = 0;
    int m_archiveStage = 0;
    int m_listingStage = 0;
    int m_purgeStage = 0;
    int m_listingFrames = 0;
    QElapsedTimer m_listingClock;
    bool m_zoomChecked = false;
    int m_typeAheadStage = 0;
    bool m_typeAheadReversePending = false;
    bool m_typeAheadReverseChecked = false;
    int m_gridTypeAheadStage = 0;
    bool m_typeAheadReentrantCancelled = false;
    QSharedPointer<QQuickItemGrabResult> m_typeAheadGrab;
    int m_sortStage = 0;
    int m_metadataSortStage = 0;
    int m_groupSortStage = 0;
    QPersistentModelIndex m_groupSortIndex;
    QPersistentModelIndex m_metadataSortIndex;
    int m_activationStage = 0;
    bool m_activationSawBusy = false;
    QSharedPointer<QQuickItemGrabResult> m_activationGrab;
    int m_sortResets = 0;
    bool m_sortSawBusy = false;
    quint64 m_sortIdentity = 0;
    QPersistentModelIndex m_sortIndex;
    bool m_hiddenChecked = false;
    int m_projectionResets = 0;
    bool m_selectionChecked = false;
    /// Single-click opening (spec 13 §3.2): 0 off, 1 waiting out the interval with the
    /// setting off, 2..4 the cancellation and opening stages, 6 done.
    int m_clickStage = 0;
    QElapsedTimer m_clickDeadline;
    /// Activations the window requested since the probe last reset the count.
    int m_clickActivations = 0;
    QVariant m_clickResult;
    QMetaObject::Connection m_clickActivated;
    /// The activation counter is connected once per run.
    bool m_clickWatched = false;
    int m_propertiesStage = 0;
    bool m_propertiesMetaChecked = false;
    bool m_propertiesWheelDone = false;
    /// REQ-META-005: the permissions editor finished every step; the frame may be captured.
    bool m_propertiesReady = false;
    bool m_inputReady = false;
    int m_inputContextStage = 0;
    QElapsedTimer m_inputContextDeadline;
    int m_clipboardStage = 0;
    int m_fileClipboardStage = 0;
    int m_nativeClipboardStage = 0;
    int m_copyJobStage = 0;
    int m_copyReportStage = 0;
    bool m_copyReportFailureChecked = false;
    bool m_copyReportPagesChecked = false;
    bool m_copyReportSearchChecked = false;
    QString m_reportFirstUri;
    int m_spaceStage = 0;
    bool m_copyJobPrimed = false;
    bool m_copyJobTargetPrimed = false;
    bool m_copyJobFinalFrameReady = false;
    bool m_copyRenameChecked = false;
    QSharedPointer<QQuickItemGrabResult> m_copyJobGrab;
    QPointer<FolderModelShim> m_clipboardCompetitor;
    QSharedPointer<QQuickItemGrabResult> m_fileClipboardGrab;
    QSharedPointer<QQuickItemGrabResult> m_prepareGrab;
    QSharedPointer<QQuickItemGrabResult> m_grab;
    QSharedPointer<QQuickItemGrabResult> m_aclEditorGrab;
    int m_aclEditorStage = 0;
    bool m_aclEditorDone = false;
    int m_aclDefaultStage = 0;
    bool m_aclDefaultDone = false;
    QElapsedTimer m_detectClock;
    QString m_detectIdleText;
    QString m_detectOriginalType;
    QString m_detectOriginalIcon;
    int m_detectStage = 0;
    bool m_detectChecked = false;
    bool m_ownerDetailScrolled = false;
    QSharedPointer<QQuickItemGrabResult> m_propertiesCapabilityGrab;
    bool m_propertiesCapabilityChecked = false;
    bool m_propertiesCapabilityLayoutReady = false;
    QSharedPointer<QQuickItemGrabResult> m_propertiesToggleGrab;
    int m_propertiesToggleStage = 0;
    bool m_propertiesToggleChecked = false;
};
}
