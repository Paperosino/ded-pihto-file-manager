# UX-08 · Сверка поверхностей интерфейса

Номера и классы исходных свидетельств взяты из coverage.md комплекта UX. Ссылки соответствуют исходникам на момент приёмки UX-08. Строки сопоставлены с 80d9ee84 по совпадающим блокам. Для № 24–26 использованы тип и id в сохранённой версии CopyDialog. Черновики вне индекса сюда не входят.

В исходной карте 97 строк стенда, 32 первой серии, 34 макета, 2 портала, 3 фона строк, 6 загрузчиков и 1 компонент без вызова. Ссылки на PNG проверены в комплекте. Один кадр может относиться к нескольким строкам. Совпадение строки исходника не доказывает прохождение сценария. Результаты реальных прогонов и ограничения перечислены в [журнале](ux-modernization.md).

| № | Исходник | Компонент | Исходное свидетельство | Кадры в комплекте |
|---|---|---|---|---|
| 1 | [AclEditorDialog · 9](../../../qml/Hics/Files/AclEditorDialog.qml#L9) | `Dialog editor` | Стенд | G11 |
| 2 | [ActionBuilder · 9](../../../qml/Hics/Files/ActionBuilder.qml#L9) | `Dialog editor` | Серия 1 | u07 |
| 3 | [ActionBuilder · 151](../../../qml/Hics/Files/ActionBuilder.qml#L151) | `HicsMenu saved` | Макет | W04 |
| 4 | [ActionBuilder · 246](../../../qml/Hics/Files/ActionBuilder.qml#L246) | `HicsMenu choices` | Стенд | K15 |
| 5 | [AnnotationDialog · 8](../../../qml/Hics/Files/AnnotationDialog.qml#L8) | `Dialog editor` | Стенд | G10 |
| 6 | [ApplicationChooser · 7](../../../qml/Hics/Files/ApplicationChooser.qml#L7) | `Dialog dialog` | Стенд | J11 |
| 7 | [ApplicationChooser · 111](../../../qml/Hics/Files/ApplicationChooser.qml#L111) | `HicsMenu actions` | Макет | W07 |
| 8 | [ArchiveWork · 7](../../../qml/Hics/Files/ArchiveWork.qml#L7) | `Dialog dialog` | Макет | O13 |
| 9 | [ArchiveWork · 187](../../../qml/Hics/Files/ArchiveWork.qml#L187) | `FilePicker picker` | Макет | O14 |
| 10 | [BatchExtraction · 7](../../../qml/Hics/Files/BatchExtraction.qml#L7) | `Dialog dialog` | Макет | L11 |
| 11 | [BatchRenameDialog · 8](../../../qml/Hics/Files/BatchRenameDialog.qml#L8) | `Dialog dialog` | Серия 1 | b17 |
| 12 | [BatchRenameDialog · 1363](../../../qml/Hics/Files/BatchRenameDialog.qml#L1363) | `Popup` | Стенд | O04 |
| 13 | [BlobPopup · 18](../../../qml/Hics/Files/BlobPopup.qml#L18) | `Popup root` | Нет вызова | — |
| 14 | [BookmarkEditor · 8](../../../qml/Hics/Files/BookmarkEditor.qml#L8) | `Dialog dialog` | Серия 1 | b07 |
| 15 | [ChecksumDialog · 8](../../../qml/Hics/Files/ChecksumDialog.qml#L8) | `Dialog dialog` | Стенд | J02 |
| 16 | [ClipboardDocumentDialog · 8](../../../qml/Hics/Files/ClipboardDocumentDialog.qml#L8) | `Dialog dialog` | Макет | I11 |
| 17 | [CollectionDialog · 8](../../../qml/Hics/Files/CollectionDialog.qml#L8) | `Dialog basket` | Стенд | B04 |
| 18 | [CommandPalette · 8](../../../qml/Hics/Files/CommandPalette.qml#L8) | `Dialog popup` | Серия 1 | a12 |
| 19 | [CompareFolders · 8](../../../qml/Hics/Files/CompareFolders.qml#L8) | `Dialog dialog` | Серия 1 | b19 |
| 20 | [ConflictPreview · 8](../../../qml/Hics/Files/ConflictPreview.qml#L8) | `Dialog root` | Стенд | M08 |
| 21 | [ConflictTable · 8](../../../qml/Hics/Files/ConflictTable.qml#L8) | `Dialog table` | Стенд | N04 |
| 22 | [ContextEditor · 8](../../../qml/Hics/Files/ContextEditor.qml#L8) | `Dialog editor` | Серия 1 | b04 |
| 23 | [CopyDialog · 8](../../../qml/Hics/Files/CopyDialog.qml#L8) | `Dialog dialog` | Серия 1 | u02 |
| 24 | [CopyDialog · 1454](../../../qml/Hics/Files/CopyDialog.qml#L1454) | `ToolTip estimateTip` | Макет | X09 |
| 25 | [CopyDialog · 1719](../../../qml/Hics/Files/CopyDialog.qml#L1719) | `DestinationPicker copyChooser` | Стенд | T04 |
| 26 | [CopyDialog · 1746](../../../qml/Hics/Files/CopyDialog.qml#L1746) | `Dialog nameCheck` | Макет | M09 |
| 27 | [CopyReportDialog · 8](../../../qml/Hics/Files/CopyReportDialog.qml#L8) | `Dialog dialog` | Макет | I10 |
| 28 | [CrashReportsDialog · 7](../../../qml/Hics/Files/CrashReportsDialog.qml#L7) | `Dialog dialog` | Стенд | B01 |
| 29 | [DesktopRouter · 7](../../../qml/Hics/Files/DesktopRouter.qml#L7) | `Dialog router` | Макет | I12 |
| 30 | [DestinationPicker · 28](../../../qml/Hics/Files/DestinationPicker.qml#L28) | `FilePicker` | Стенд | T04 |
| 31 | [DiskUsage · 8](../../../qml/Hics/Files/DiskUsage.qml#L8) | `Dialog dialog` | Серия 1 | b16 |
| 32 | [FileDelegate · 979](../../../qml/Hics/Files/FileDelegate.qml#L979) | `Popup previewTip` | Стенд | U02 |
| 33 | [FilePicker · 9](../../../qml/Hics/Files/FilePicker.qml#L9) | `Dialog dialog` | Стенд | B17 |
| 34 | [FileView · 1113](../../../qml/Hics/Files/FileView.qml#L1113) | `Dialog trashAll` | Макет | Z03 |
| 35 | [FileView · 1403](../../../qml/Hics/Files/FileView.qml#L1403) | `HicsMenu` | Стенд | H10 |
| 36 | [FileView · 1452](../../../qml/Hics/Files/FileView.qml#L1452) | `HicsMenu` | Стенд | H09 |
| 37 | [FileView · 1489](../../../qml/Hics/Files/FileView.qml#L1489) | `HicsMenu` | Стенд | H08 |
| 38 | [FileView · 1895](../../../qml/Hics/Files/FileView.qml#L1895) | `HicsMenu` | Стенд | I05 |
| 39 | [FileView · 1974](../../../qml/Hics/Files/FileView.qml#L1974) | `HicsMenu` | Стенд | I04 |
| 40 | [FileView · 2025](../../../qml/Hics/Files/FileView.qml#L2025) | `HicsMenu` | Стенд | I03 |
| 41 | [GitInspector · 7](../../../qml/Hics/Files/GitInspector.qml#L7) | `Dialog inspector` | Стенд | J12 |
| 42 | [HicsFileManager · 10](../../../qml/Hics/Files/HicsFileManager.qml#L10) | `ApplicationWindow window` | Серия 1 | a01 |
| 43 | [HicsFileManager · 1817](../../../qml/Hics/Files/HicsFileManager.qml#L1817) | `HicsMenu` | Серия 1 | a13 |
| 44 | [HicsFileManager · 1834](../../../qml/Hics/Files/HicsFileManager.qml#L1834) | `HicsMenu` | Стенд | D02 |
| 45 | [HicsFileManager · 1891](../../../qml/Hics/Files/HicsFileManager.qml#L1891) | `HicsMenu` | Стенд | D04 |
| 46 | [HicsFileManager · 1922](../../../qml/Hics/Files/HicsFileManager.qml#L1922) | `HicsMenu` | Стенд | D06 |
| 47 | [HicsFileManager · 1989](../../../qml/Hics/Files/HicsFileManager.qml#L1989) | `HicsMenu` | Стенд | D08 |
| 48 | [HicsFileManager · 2023](../../../qml/Hics/Files/HicsFileManager.qml#L2023) | `HicsMenu` | Стенд | D10 |
| 49 | [HicsFileManager · 2529](../../../qml/Hics/Files/HicsFileManager.qml#L2529) | `HicsMenu selectionMenu` | Стенд | A05 |
| 50 | [HicsFileManager · 2698](../../../qml/Hics/Files/HicsFileManager.qml#L2698) | `HicsMenu viewMenu` | Стенд | A03 |
| 51 | [HicsFileManager · 2831](../../../qml/Hics/Files/HicsFileManager.qml#L2831) | `HicsMenu` | Макет | P09 |
| 52 | [HicsFileManager · 2863](../../../qml/Hics/Files/HicsFileManager.qml#L2863) | `HicsMenu` | Стенд | E02 |
| 53 | [HicsFileManager · 2881](../../../qml/Hics/Files/HicsFileManager.qml#L2881) | `HicsMenu viewOptionsMenu` | Стенд | E03 |
| 54 | [HicsFileManager · 2918](../../../qml/Hics/Files/HicsFileManager.qml#L2918) | `HicsMenu` | Стенд | E04 |
| 55 | [HicsFileManager · 2939](../../../qml/Hics/Files/HicsFileManager.qml#L2939) | `HicsMenu folderArtSettings` | Стенд | E05 |
| 56 | [HicsFileManager · 2969](../../../qml/Hics/Files/HicsFileManager.qml#L2969) | `HicsMenu` | Стенд | E06 |
| 57 | [HicsFileManager · 2998](../../../qml/Hics/Files/HicsFileManager.qml#L2998) | `HicsMenu` | Стенд | E07 |
| 58 | [HicsFileManager · 3058](../../../qml/Hics/Files/HicsFileManager.qml#L3058) | `HicsMenu` | Стенд | E08 |
| 59 | [HicsFileManager · 3110](../../../qml/Hics/Files/HicsFileManager.qml#L3110) | `HicsMenu` | Стенд | P07 |
| 60 | [HicsFileManager · 3129](../../../qml/Hics/Files/HicsFileManager.qml#L3129) | `HicsMenu` | Стенд | P08 |
| 61 | [HicsFileManager · 3225](../../../qml/Hics/Files/HicsFileManager.qml#L3225) | `HicsMenu` | Стенд | E09 |
| 62 | [HicsFileManager · 3239](../../../qml/Hics/Files/HicsFileManager.qml#L3239) | `HicsMenu` | Стенд | E10 |
| 63 | [HicsFileManager · 3260](../../../qml/Hics/Files/HicsFileManager.qml#L3260) | `HicsMenu` | Стенд | E11 |
| 64 | [HicsFileManager · 3310](../../../qml/Hics/Files/HicsFileManager.qml#L3310) | `HicsMenu` | Стенд | E12 |
| 65 | [HicsFileManager · 3375](../../../qml/Hics/Files/HicsFileManager.qml#L3375) | `HicsMenu` | Стенд | A08 |
| 66 | [HicsFileManager · 3478](../../../qml/Hics/Files/HicsFileManager.qml#L3478) | `HicsMenu openMenu` | Стенд | A07 |
| 67 | [HicsFileManager · 3780](../../../qml/Hics/Files/HicsFileManager.qml#L3780) | `HicsMenu moreMenu` | Стенд | V09 |
| 68 | [HicsFileManager · 3819](../../../qml/Hics/Files/HicsFileManager.qml#L3819) | `HicsMenu tabMenu` | Стенд | A11 |
| 69 | [HicsFileManager · 3917](../../../qml/Hics/Files/HicsFileManager.qml#L3917) | `HicsMenu historyMenu` | Стенд | P17 |
| 70 | [HicsFileManager · 4000](../../../qml/Hics/Files/HicsFileManager.qml#L4000) | `MenuPlate` | Фон строки | P17 |
| 71 | [HicsFileManager · 4064](../../../qml/Hics/Files/HicsFileManager.qml#L4064) | `ChecksumDialog checksums` | Стенд | J02 |
| 72 | [HicsFileManager · 4332](../../../qml/Hics/Files/HicsFileManager.qml#L4332) | `Drawer placesDrawer` | Стенд | S07 |
| 73 | [HicsFileManager · 4861](../../../qml/Hics/Files/HicsFileManager.qml#L4861) | `RecoveryDialog recoveryDialog` | Стенд | B07 |
| 74 | [HicsFileManager · 4906](../../../qml/Hics/Files/HicsFileManager.qml#L4906) | `DialogHost copyReportLoader` | Загрузчик | — |
| 75 | [HicsFileManager · 4909](../../../qml/Hics/Files/HicsFileManager.qml#L4909) | `CopyReportDialog` | Макет | I10 |
| 76 | [HicsFileManager · 4926](../../../qml/Hics/Files/HicsFileManager.qml#L4926) | `DialogHost propertyChooserLoader` | Загрузчик | — |
| 77 | [HicsFileManager · 4929](../../../qml/Hics/Files/HicsFileManager.qml#L4929) | `PropertyColumnDialog` | Стенд | B10 |
| 78 | [HicsFileManager · 4935](../../../qml/Hics/Files/HicsFileManager.qml#L4935) | `PropertiesDialog properties` | Серия 1 | a08 |
| 79 | [HicsFileManager · 5002](../../../qml/Hics/Files/HicsFileManager.qml#L5002) | `FilePicker pastePicker` | Стенд | B17 |
| 80 | [HicsFileManager · 5063](../../../qml/Hics/Files/HicsFileManager.qml#L5063) | `DialogHost moveDialogLoader` | Загрузчик | — |
| 81 | [HicsFileManager · 5066](../../../qml/Hics/Files/HicsFileManager.qml#L5066) | `MoveDialog` | Серия 1 | u03 |
| 82 | [HicsFileManager · 5099](../../../qml/Hics/Files/HicsFileManager.qml#L5099) | `Dialog tarDialog` | Серия 1 | u04 |
| 83 | [HicsFileManager · 5365](../../../qml/Hics/Files/HicsFileManager.qml#L5365) | `DialogHost permanentDeleteLoader` | Загрузчик | — |
| 84 | [HicsFileManager · 5368](../../../qml/Hics/Files/HicsFileManager.qml#L5368) | `PermanentDeleteDialog` | Серия 1 | u05 |
| 85 | [HicsFileManager · 5470](../../../qml/Hics/Files/HicsFileManager.qml#L5470) | `CopyDialog copyDialog` | Серия 1 | u02 |
| 86 | [HicsFileManager · 5985](../../../qml/Hics/Files/HicsFileManager.qml#L5985) | `ShareDialog shareDialog` | Стенд | J09 |
| 87 | [HicsFileManager · 5997](../../../qml/Hics/Files/HicsFileManager.qml#L5997) | `RiskDialog riskDialog` | Макет | B15 |
| 88 | [HicsFileManager · 8246](../../../qml/Hics/Files/HicsFileManager.qml#L8246) | `StorageDialog` | Стенд | B05 |
| 89 | [HicsFileManager · 8287](../../../qml/Hics/Files/HicsFileManager.qml#L8287) | `SearchDialog searchDialog` | Серия 1 | b02 |
| 90 | [HicsFileManager · 8337](../../../qml/Hics/Files/HicsFileManager.qml#L8337) | `Dialog visitFinder` | Стенд | B11 |
| 91 | [HicsFileManager · 8530](../../../qml/Hics/Files/HicsFileManager.qml#L8530) | `Dialog namedSets` | Серия 1 | b10 |
| 92 | [HicsFileManager · 8797](../../../qml/Hics/Files/HicsFileManager.qml#L8797) | `Dialog patternDialog` | Серия 1 | b09 |
| 93 | [HicsFileManager · 8968](../../../qml/Hics/Files/HicsFileManager.qml#L8968) | `Dialog undoConflict` | Макет | I09 |
| 94 | [HicsFileManager · 9030](../../../qml/Hics/Files/HicsFileManager.qml#L9030) | `DialogHost batchRenameDialogLoader` | Загрузчик | — |
| 95 | [HicsFileManager · 9033](../../../qml/Hics/Files/HicsFileManager.qml#L9033) | `BatchRenameDialog` | Серия 1 | b17 |
| 96 | [HicsFileManager · 10129](../../../qml/Hics/Files/HicsFileManager.qml#L10129) | `TelemetryDialog telemetryDialog` | Стенд | B02 |
| 97 | [HicsFileManager · 10133](../../../qml/Hics/Files/HicsFileManager.qml#L10133) | `DialogHost crashReportsLoader` | Загрузчик | — |
| 98 | [HicsFileManager · 10136](../../../qml/Hics/Files/HicsFileManager.qml#L10136) | `CrashReportsDialog` | Стенд | B01 |
| 99 | [HicsFileManager · 10180](../../../qml/Hics/Files/HicsFileManager.qml#L10180) | `Dialog elementHelpDialog` | Стенд | B12 |
| 100 | [HicsFileManager · 10315](../../../qml/Hics/Files/HicsFileManager.qml#L10315) | `ImageActionDialog imageActions` | Стенд | J04 |
| 101 | [HicsFileManager · 10319](../../../qml/Hics/Files/HicsFileManager.qml#L10319) | `ClipboardDocumentDialog clipboardDocument` | Макет | I11 |
| 102 | [HicsFileManager · 10529](../../../qml/Hics/Files/HicsFileManager.qml#L10529) | `CollectionDialog collection` | Стенд | B04 |
| 103 | [HicsFileManager · 10537](../../../qml/Hics/Files/HicsFileManager.qml#L10537) | `Dialog tabFinder` | Стенд | A12 |
| 104 | [HicsFileManager · 10792](../../../qml/Hics/Files/HicsFileManager.qml#L10792) | `WorkspaceDialog workspacePicker` | Серия 1 | b08 |
| 105 | [HicsMenuItem · 123](../../../qml/Hics/Files/HicsMenuItem.qml#L123) | `MenuPlate` | Фон строки | D02 |
| 106 | [ImageActionDialog · 8](../../../qml/Hics/Files/ImageActionDialog.qml#L8) | `Dialog dialog` | Стенд | J04 |
| 107 | [KeyEditor · 8](../../../qml/Hics/Files/KeyEditor.qml#L8) | `Dialog editor` | Серия 1 | b05 |
| 108 | [KeyEditor · 462](../../../qml/Hics/Files/KeyEditor.qml#L462) | `Dialog resetConfirm` | Стенд | G06 |
| 109 | [MenuOption · 69](../../../qml/Hics/Files/MenuOption.qml#L69) | `MenuPlate` | Фон строки | E04 |
| 110 | [MetadataTip · 6](../../../qml/Hics/Files/MetadataTip.qml#L6) | `ToolTip tip` | Серия 1 | tip |
| 111 | [MoveDialog · 5](../../../qml/Hics/Files/MoveDialog.qml#L5) | `FilePicker` | Серия 1 | u03 |
| 112 | [OperationCenter · 9](../../../qml/Hics/Files/OperationCenter.qml#L9) | `Dialog center` | Стенд | B08 |
| 113 | [OperationCenter · 37](../../../qml/Hics/Files/OperationCenter.qml#L37) | `CopyDialog extra` | Макет | Z05 |
| 114 | [OperationCenter · 76](../../../qml/Hics/Files/OperationCenter.qml#L76) | `CopyReportDialog details` | Макет | Z06 |
| 115 | [OwnershipDialog · 8](../../../qml/Hics/Files/OwnershipDialog.qml#L8) | `Dialog editor` | Стенд | G13 |
| 116 | [PairedNavigation · 8](../../../qml/Hics/Files/PairedNavigation.qml#L8) | `Dialog pair` | Макет | I08 |
| 117 | [PermanentDeleteDialog · 12](../../../qml/Hics/Files/PermanentDeleteDialog.qml#L12) | `Dialog dialog` | Серия 1 | u05 |
| 118 | [PhotoReview · 8](../../../qml/Hics/Files/PhotoReview.qml#L8) | `Dialog dialog` | Стенд | M03 |
| 119 | [PlacesSidebar · 802](../../../qml/Hics/Files/PlacesSidebar.qml#L802) | `Dialog repair` | Макет | K08 |
| 120 | [PlacesSidebar · 913](../../../qml/Hics/Files/PlacesSidebar.qml#L913) | `Dialog transfer` | Макет | K07 |
| 121 | [PlacesSidebar · 1010](../../../qml/Hics/Files/PlacesSidebar.qml#L1010) | `Dialog importReview` | Макет | K09 |
| 122 | [PlacesSidebar · 1126](../../../qml/Hics/Files/PlacesSidebar.qml#L1126) | `HicsMenu placeMenu` | Стенд | K06 |
| 123 | [PortalPicker · 10](../../../qml/Hics/Files/PortalPicker.qml#L10) | `ApplicationWindow host` | Портал | file |
| 124 | [PortalPicker · 67](../../../qml/Hics/Files/PortalPicker.qml#L67) | `FilePicker picker` | Портал | multiple |
| 125 | [ProjectFiles · 7](../../../qml/Hics/Files/ProjectFiles.qml#L7) | `Dialog dialog` | Стенд | B09 |
| 126 | [PropertiesDialog · 8](../../../qml/Hics/Files/PropertiesDialog.qml#L8) | `Dialog dialog` | Серия 1 | a08 |
| 127 | [PropertiesDialog · 419](../../../qml/Hics/Files/PropertiesDialog.qml#L419) | `Popup timeline` | Макет | X05 |
| 128 | [PropertiesDialog · 1814](../../../qml/Hics/Files/PropertiesDialog.qml#L1814) | `AnnotationDialog` | Стенд | G10 |
| 129 | [PropertiesDialog · 1826](../../../qml/Hics/Files/PropertiesDialog.qml#L1826) | `OwnershipDialog` | Стенд | G13 |
| 130 | [PropertiesDialog · 1841](../../../qml/Hics/Files/PropertiesDialog.qml#L1841) | `AclEditorDialog` | Стенд | G11 |
| 131 | [PropertiesDialog · 1849](../../../qml/Hics/Files/PropertiesDialog.qml#L1849) | `Dialog extensions` | Стенд | G09 |
| 132 | [PropertyColumnDialog · 8](../../../qml/Hics/Files/PropertyColumnDialog.qml#L8) | `Dialog chooser` | Стенд | B10 |
| 133 | [QuickView · 10](../../../qml/Hics/Files/QuickView.qml#L10) | `Dialog quickView` | Серия 1 | u06 |
| 134 | [QuickView · 1017](../../../qml/Hics/Files/QuickView.qml#L1017) | `HicsMenu slideMenu` | Стенд | J07 |
| 135 | [RecoveryDialog · 7](../../../qml/Hics/Files/RecoveryDialog.qml#L7) | `Dialog dialog` | Стенд | B07 |
| 136 | [RiskDialog · 7](../../../qml/Hics/Files/RiskDialog.qml#L7) | `Dialog dialog` | Макет | B15 |
| 137 | [SearchDialog · 9](../../../qml/Hics/Files/SearchDialog.qml#L9) | `Dialog dialog` | Серия 1 | b02 |
| 138 | [SearchDialog · 393](../../../qml/Hics/Files/SearchDialog.qml#L393) | `Dialog coverageDialog` | Стенд | G02 |
| 139 | [SearchDialog · 486](../../../qml/Hics/Files/SearchDialog.qml#L486) | `Dialog builder` | Стенд | G03 |
| 140 | [SearchDialog · 639](../../../qml/Hics/Files/SearchDialog.qml#L639) | `Dialog deletion` | Макет | R03 |
| 141 | [SettingsCenter · 8](../../../qml/Hics/Files/SettingsCenter.qml#L8) | `Dialog center` | Серия 1 | a11 |
| 142 | [SettingsCenter · 238](../../../qml/Hics/Files/SettingsCenter.qml#L238) | `HicsMenu categories` | Стенд | K11 |
| 143 | [SettingsCenter · 362](../../../qml/Hics/Files/SettingsCenter.qml#L362) | `HicsMenu choices` | Стенд | N10 |
| 144 | [SettingsTransfer · 7](../../../qml/Hics/Files/SettingsTransfer.qml#L7) | `Dialog panel` | Стенд | B03 |
| 145 | [ShareDialog · 8](../../../qml/Hics/Files/ShareDialog.qml#L8) | `Dialog dialog` | Стенд | J09 |
| 146 | [SmartFolders · 8](../../../qml/Hics/Files/SmartFolders.qml#L8) | `Dialog editor` | Стенд | G04 |
| 147 | [SmartFolders · 279](../../../qml/Hics/Files/SmartFolders.qml#L279) | `DestinationPicker scopePicker` | Макет | R06 |
| 148 | [StorageDialog · 9](../../../qml/Hics/Files/StorageDialog.qml#L9) | `Dialog dialog` | Стенд | B05 |
| 149 | [StorageDialog · 2347](../../../qml/Hics/Files/StorageDialog.qml#L2347) | `HicsMenu volumeMenu` | Макет | W10 |
| 150 | [StorageDialog · 2541](../../../qml/Hics/Files/StorageDialog.qml#L2541) | `Dialog ejectReview` | Макет | T06 |
| 151 | [StorageDialog · 2675](../../../qml/Hics/Files/StorageDialog.qml#L2675) | `DestinationPicker downloadPicker` | Стенд | Q06 |
| 152 | [StorageDialog · 2685](../../../qml/Hics/Files/StorageDialog.qml#L2685) | `FilePicker uploadPicker` | Стенд | Q07 |
| 153 | [TelemetryDialog · 7](../../../qml/Hics/Files/TelemetryDialog.qml#L7) | `Dialog dialog` | Стенд | B02 |
| 154 | [TextPasteMenu · 10](../../../qml/Hics/Files/TextPasteMenu.qml#L10) | `HicsMenu menu` | Стенд | S05 |
| 155 | [ToolbarButton · 117](../../../qml/Hics/Files/ToolbarButton.qml#L117) | `ToolTip toolTip` | Макет | AA03 |
| 156 | [ToolbarEditor · 8](../../../qml/Hics/Files/ToolbarEditor.qml#L8) | `Dialog editor` | Серия 1 | b03 |
| 157 | [TrashPanel · 15](../../../qml/Hics/Files/TrashPanel.qml#L15) | `Dialog panel` | Серия 1 | trash |
| 158 | [TrashPanel · 872](../../../qml/Hics/Files/TrashPanel.qml#L872) | `Dialog confirmEmpty` | Макет | K02 |
| 159 | [TrashPanel · 955](../../../qml/Hics/Files/TrashPanel.qml#L955) | `Dialog purgeDialog` | Макет | K03 |
| 160 | [TrashPanel · 1037](../../../qml/Hics/Files/TrashPanel.qml#L1037) | `Dialog reportDialog` | Макет | K04 |
| 161 | [TrashPanel · 1092](../../../qml/Hics/Files/TrashPanel.qml#L1092) | `Dialog conflictDialog` | Макет | K05 |
| 162 | [WorkspaceDialog · 8](../../../qml/Hics/Files/WorkspaceDialog.qml#L8) | `Dialog picker` | Серия 1 | b08 |
| 163 | [HicsMenu · 19](../../../qml/Hics/Files/HicsMenu.qml#L19) | `MenuControl` | Серия 1 | a13 |
| 164 | [ContextProjection · 9](../../../qml/Hics/Files/ContextProjection.qml#L9) | `HicsMenu sectionFactory` | Макет | Y06 |
| 165 | [FileView · 1314](../../../qml/Hics/Files/FileView.qml#L1314) | `HicsMenu treeMenuFactory` | Стенд | H07 |
| 166 | [FileView · 1578](../../../qml/Hics/Files/FileView.qml#L1578) | `HicsMenu hoverMenuLoaderFactory` | Стенд | U03 |
| 167 | [FileView · 1650](../../../qml/Hics/Files/FileView.qml#L1650) | `HicsMenu backgroundMenuFactory` | Стенд | J13 |
| 168 | [FileView · 1664](../../../qml/Hics/Files/FileView.qml#L1664) | `PasteModeMenu` | Стенд | J14 |
| 169 | [FileView · 1724](../../../qml/Hics/Files/FileView.qml#L1724) | `HicsMenu entryMenuFactory` | Стенд | I02 |
| 170 | [FileView · 4659](../../../qml/Hics/Files/FileView.qml#L4659) | `HicsMenu PasteModeMenu` | Стенд | J14 |
| 171 | [FileView · 4685](../../../qml/Hics/Files/FileView.qml#L4685) | `PasteModeMenu` | Стенд | N14 |
| 172 | [FileView · 5130](../../../qml/Hics/Files/FileView.qml#L5130) | `Dialog templatePickerFactory` | Стенд | O05 |
| 173 | [HicsFileManager · 3441](../../../qml/Hics/Files/HicsFileManager.qml#L3441) | `GroupMenu` | Стенд | V04 |
| 174 | [HicsFileManager · 6146](../../../qml/Hics/Files/HicsFileManager.qml#L6146) | `HicsMenu GroupMenu` | Стенд | M10 |
| 175 | [HicsFileManager · 6198](../../../qml/Hics/Files/HicsFileManager.qml#L6198) | `GroupMenu` | Стенд | M10 |
