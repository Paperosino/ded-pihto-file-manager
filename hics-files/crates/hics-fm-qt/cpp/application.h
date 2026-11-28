#pragma once
#include <QObject>
#include <QPointer>
#include <QPersistentModelIndex>
#include <QQmlApplicationEngine>
#include <QSharedPointer>
#include <QQuickItemGrabResult>
namespace hics {
class FolderModelShim;
void load_ui(QQmlApplicationEngine& engine);

bool roots_ready(const QQmlApplicationEngine& engine);
int run_gui_test(QQmlApplicationEngine& engine, const QString& output, int expected);
class SmokeProbe : public QObject {
    Q_OBJECT
    friend struct SmokeProbeAccess;
public:
    SmokeProbe(QQmlApplicationEngine& engine, QString output, int expected);
public slots:
    void check();
    void watch_applied();
    void timed_out();
    void cancel_reentrant_typeahead();
    void properties_closed();
    void properties_scrolled();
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
    bool m_viewStateChecked = false;
    bool m_captionChecked = false;
    bool m_keysChecked = false;
    bool m_globalViewChecked = false;
    bool m_headerChecked = false;
    bool m_columnwChecked = false;
    bool m_treeChecked = false;
    bool m_splitChecked = false;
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
    int m_propertiesStage = 0;
    bool m_propertiesWheelDone = false;
    bool m_inputReady = false;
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
};
}
