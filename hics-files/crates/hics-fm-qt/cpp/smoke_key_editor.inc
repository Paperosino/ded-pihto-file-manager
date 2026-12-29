    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_KEYBOARD")) {
        auto *editor=root->findChild<QObject*>("keyEditor");
        auto *rows=root->findChild<QQuickItem*>("shortcutList");
        if (!editor || !rows) {fail("missing key editor");return;}
        if (!editor->property("visible").toBool() && rows->property("count").toInt() != 0) {
            fail("hidden shortcut list retained results"); return;
        }
        const auto item=[&](const char* id){return root->findChild<QQuickItem*>(id);};
        const auto activate = [&](const char *id) {
            auto *focused = window->activeFocusItem();
            if (!focused || focused->objectName() != id) {
                key(Qt::Key_Tab);
                return false;
            }
            key(Qt::Key_Space);
            return true;
        };
        auto rawKeys=root->property("configuredKeys");
        if(rawKeys.canConvert<QJSValue>())rawKeys=rawKeys.value<QJSValue>().toVariant();
        const auto keys=rawKeys.toMap();
        if(timer.elapsed()>8500)qWarning()<<"key stage"<<step<<editor->property("message")<<keys.keys();
        const auto message=editor->property("message").toString();
        const auto config=qEnvironmentVariable("XDG_CONFIG_HOME")+"/hics-fm/";
        switch(step){
        case 0:
            view->forceActiveFocus();
            key(Qt::Key_U,Qt::ControlModifier|Qt::ShiftModifier);
            step=17;return;
        case 17:
            if(window->visibility()!=QWindow::FullScreen)return;
            key(Qt::Key_U,Qt::ControlModifier|Qt::ShiftModifier);
            step=18;return;
        case 18:
            if(window->visibility()==QWindow::FullScreen)return;
            key(Qt::Key_K,Qt::ControlModifier);step=1;return;
        case 1: if(!input->hasActiveFocus())return;query("keyboardEdit");++step;return;
        case 2: if(selected!="keyboardEdit")return;key(Qt::Key_Return);++step;return;
        case 3:
            if(!rows->hasActiveFocus())return;
            key(Qt::Key_Return);++step;return;
        case 4:
            if(editor->property("recording").toString()!="fullscreen"){fail("record first action");return;}
            key(Qt::Key_T,Qt::ControlModifier);++step;return;
        case 5:
            if(editor->property("conflict").toString()!="newTab" || message.isEmpty() || keys.contains("fullscreen")){
                fail("conflict detection");return;
            }
            if(!window->grabWindow().save(m_output+".conflict.png")){fail("conflict frame");return;}
            key(Qt::Key_Space);++step;return;
        case 6:
            if(!keys.contains("fullscreen"))return;
            if(keys["fullscreen"].toList().isEmpty() || keys["fullscreen"].toList().first().toString()!="Ctrl+T" || !keys["newTab"].toList().isEmpty()){fail("invalid reassignment");return;}
            if(!activate("scheme-dolphin"))return;
            ++step;return;
        case 7:
            if(keys["_scheme"]!="dolphin")return;
            if(!keys.contains("fullscreen")){fail("scheme lost override");return;}
            if(!activate("keyExport"))return;
            ++step;return;
        case 8:
            if(!message.endsWith("shortcuts.json") || !QFile::exists(config+"shortcuts.json"))return;
            if(!activate("keyReset"))return;
            ++step;return;
        case 9:
            if(keys.contains("fullscreen"))return;
            if(!keys.contains("newTab")){fail("single reset");return;}
            if(!activate("keyResetAll"))return;
            ++step;return;
        case 10:
            if(keys["_scheme"]=="default" || keys["_scheme"]!="dolphin" || !keys.contains("newTab")){
                fail("reset before confirmation");return;
            }
            if(!editor->property("confirmingReset").toBool())return;
            if(!activate("keyResetConfirmButton"))return;
            step=19;return;
        case 19:
            if(keys["_scheme"]!="default" || keys.contains("newTab"))return;
            if(!activate("keyImport"))return;
            step=11;return;
        case 11:
            if(!item("applyKeyImport") || !item("applyKeyImport")->hasActiveFocus())return;
            key(Qt::Key_Space);++step;return;
        case 12:
            if(keys["_scheme"]!="dolphin" || !keys.contains("fullscreen"))return;
            if(!activate("keyPdf"))return;
            ++step;return;
        case 13:
            if(!message.endsWith("shortcuts.pdf") || !QFile::exists(config+"shortcuts.pdf"))return;
            if(!window->grabWindow().save(m_output)){fail("editor frame");return;}
            key(Qt::Key_Escape);++step;return;
        case 14:
            if(editor->property("visible").toBool())return;
            view->forceActiveFocus();
            key(Qt::Key_T,Qt::ControlModifier);++step;return;
        case 15:
            if(window->visibility()!=QWindow::FullScreen)return;
            key(Qt::Key_T,Qt::ControlModifier);++step;return;
        case 16:
            if(window->visibility()==QWindow::FullScreen)return;
            std::fprintf(stderr,"PASS keyboard profile live shortcuts\n");
            step=99;finishSmoke(0);return;
        default:fail("keyboard stage");return;
        }
    }
