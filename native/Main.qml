// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Dialogs

ApplicationWindow {
    id: win
    visible: true
    width: 1120
    height: 740
    minimumWidth: 620
    minimumHeight: 440
    title: "GoreeCloud Files — Native development preview"
    property bool dark: false
    property bool gridMode: false
    readonly property bool browseReady: !browser.busy && (browser.sessionState==="sample" || browser.sessionState==="active") && !chooser.visible
    function handleFileKey(event, grid) {
        if (!browseReady) return
        const shift = (event.modifiers & Qt.ShiftModifier) !== 0
        const ctrl = (event.modifiers & Qt.ControlModifier) !== 0
        if (event.modifiers & (Qt.AltModifier | Qt.MetaModifier)) return
        if (ctrl) {
            if (event.key === Qt.Key_A && !shift) { browser.selectShown(); event.accepted=true }
            return
        }
        let columns = grid ? Math.max(1,Math.floor(fileGrid.width/fileGrid.cellWidth)) : 1
        switch(event.key) {
        case Qt.Key_Up: browser.stepCursor(-columns,shift); break
        case Qt.Key_Down: browser.stepCursor(columns,shift); break
        case Qt.Key_Left: if (!grid) return; browser.stepCursor(-1,shift); break
        case Qt.Key_Right: if (!grid) return; browser.stepCursor(1,shift); break
        case Qt.Key_Home: browser.moveCursor(0,shift); break
        case Qt.Key_End: browser.moveCursor(browser.entries.length-1,shift); break
        case Qt.Key_Space: if (!shift) browser.toggleCursor(); else return; break
        case Qt.Key_Return:
        case Qt.Key_Enter: if (!shift) { query.clear(); browser.openCursor() } else return; break
        case Qt.Key_Escape: browser.clearSelection(); break
        case Qt.Key_I: if (!shift) browser.inspectCursor(); else return; break
        default: return
        }
        event.accepted=true
    }
    function focusFiles() {
        if (!browseReady) return
        const view = gridMode ? fileGrid : fileList
        view.forceActiveFocus()
        if (browser.cursorIndex<0 && browser.entries.length>0) browser.moveCursor(0,false)
    }
    Shortcut {
        sequence: "Ctrl+F"
        enabled: win.browseReady
        onActivated: { query.forceActiveFocus(); query.selectAll() }
    }
    Shortcut {
        sequence: "F5"
        enabled: win.browseReady && (fileList.activeFocus || fileGrid.activeFocus)
        onActivated: { query.clear(); browser.refresh() }
    }
    Shortcut {
        sequence: "Alt+Left"
        enabled: win.browseReady && (fileList.activeFocus || fileGrid.activeFocus) && browser.canBack
        onActivated: { query.clear(); browser.back() }
    }
    Shortcut {
        sequence: "Alt+Right"
        enabled: win.browseReady && (fileList.activeFocus || fileGrid.activeFocus) && browser.canForward
        onActivated: { query.clear(); browser.forward() }
    }
    Shortcut {
        sequence: "Alt+Up"
        enabled: win.browseReady && (fileList.activeFocus || fileGrid.activeFocus) && browser.canUp
        onActivated: { query.clear(); browser.up() }
    }
    Shortcut { sequence: "Ctrl+T"; enabled: win.browseReady && browser.tabCount<8; onActivated: browser.newTab() }
    Shortcut { sequence: "Ctrl+W"; enabled: win.browseReady && browser.tabCount>1; onActivated: browser.closeTab() }
    Shortcut { sequence: "Ctrl+Tab"; enabled: win.browseReady && browser.tabCount>1; onActivated: browser.switchTab((browser.activeTab+1)%browser.tabCount) }
    GcTokens { id: tokens; dark: win.dark }
    color: tokens.canvas
    Connections {
        target: browser
        function onChanged() { if(browser.sessionState==="closed")query.clear() }
        function onTabChanged() { query.clear() }
    }
    FolderDialog {
        id: chooser
        title: "Choose a folder for read-only access"
        onAccepted: { query.text=""; browser.prepareFolder(selectedFolder) }
    }
    component Action: Button {
        id: control
        property bool activeChoice: false
        implicitHeight: tokens.control
        padding: tokens.space3
        font.pixelSize: tokens.support
        contentItem: Text { text: control.text; color: control.enabled ? tokens.text : tokens.soft; horizontalAlignment: Text.AlignHCenter; verticalAlignment: Text.AlignVCenter; font: control.font }
        background: Rectangle { radius: tokens.radiusSm; color: control.down || control.activeChoice ? tokens.container : control.hovered ? tokens.tonal : tokens.surface; border.color: control.activeFocus ? tokens.brand : tokens.outlineSoft; border.width: control.activeFocus ? 2 : 1 }
    }
    component Pick: CheckBox {
        id: pick
        implicitWidth: tokens.control; implicitHeight: tokens.control
        indicator: Rectangle {
            x: (pick.width-width)/2; y: (pick.height-height)/2
            width: 20; height: 20; radius: 5
            color: pick.checked ? tokens.brand : tokens.surface
            border.color: pick.activeFocus ? tokens.brand : tokens.outlineSoft
            border.width: pick.activeFocus ? 2 : 1
            Text { anchors.centerIn: parent; text: "✓"; visible: pick.checked; font.bold: true; font.pixelSize: 15; color: win.dark ? tokens.canvas : tokens.surface }
        }
    }
    component LabelText: Label { color: tokens.text; font.pixelSize: tokens.support; textFormat: Text.PlainText }
    ColumnLayout {
        anchors.fill: parent
        anchors.margins: tokens.space4
        spacing: tokens.space3
        Rectangle {
            Layout.fillWidth: true; Layout.preferredHeight: 88
            color: tokens.surface; radius: tokens.radiusMd
            RowLayout {
                anchors.fill: parent; anchors.margins: tokens.space3
                Image { objectName: "approvedIcon"; Layout.preferredWidth: 48; Layout.preferredHeight: 48; source: "qrc:/identity/app-icon.svg"; fillMode: Image.PreserveAspectFit }
                ColumnLayout {
                    spacing: 0
                    LabelText { text: "GOREECLOUD"; color: tokens.brand; font.bold: true }
                    LabelText { text: "Files"; font.pixelSize: tokens.section; font.bold: true }
                    LabelText { text: "My files. My devices. My control."; color: tokens.soft }
                }
                Item { Layout.fillWidth: true }
                LabelText { text: browser.sessionState==="sample" ? "Native preview · sample files" : "Native preview · local access"; color: tokens.soft; visible: win.width > 850 }
                Action { text: win.dark ? "Light" : "Dark"; Accessible.name: "Switch appearance"; onClicked: win.dark = !win.dark }
            }
        }
        Rectangle {
            Layout.fillWidth: true; Layout.fillHeight: true
            color: tokens.surface; radius: tokens.radiusMd
            RowLayout {
                anchors.fill: parent; anchors.margins: tokens.space3; spacing: tokens.space3
                Rectangle {
                    Layout.preferredWidth: win.width > 850 ? 170 : 110; Layout.fillHeight: true
                    color: tokens.canvas; radius: tokens.radiusSm
                    ColumnLayout {
                        anchors.fill: parent; anchors.margins: tokens.space2; spacing: tokens.space2
                        LabelText { text: "STORAGE"; color: tokens.soft; font.bold: true }
                        Action { text: "Choose folder"; Layout.fillWidth: true; enabled: !browser.busy && (browser.sessionState==="sample"||browser.sessionState==="closed"); onClicked: chooser.open() }
                        Action { text: "Sample files"; Layout.fillWidth: true; visible: browser.sessionState==="closed"; onClicked: { query.text=""; browser.sampleMode() } }
                        Action { text: "Close access"; Layout.fillWidth: true; visible: browser.sessionState!=="sample"&&browser.sessionState!=="closed"; onClicked: { query.text=""; browser.revokeFolder() } }
                        Action { text: "Home"; Layout.fillWidth: true; enabled: !browser.busy&&(browser.sessionState==="sample"||browser.sessionState==="active"); onClicked: { query.text=""; browser.home() } }
                        Repeater {
                            model: browser.sessionState==="sample" ? ["Documents","Pictures","Downloads","Projects","Empty"] : []
                            delegate: Action {
                                required property string modelData
                                text: modelData; Layout.fillWidth: true; enabled: !browser.busy
                                onClicked: { query.text=""; browser.place(modelData) }
                            }
                        }
                        LabelText { text: browser.sessionState==="sample" ? "Sample storage" : "Local folder"; color: tokens.brand; font.bold: true; Layout.fillWidth: true; wrapMode: Text.WordWrap }
                        LabelText { text: browser.sessionState==="active" ? "Read-only\n30-minute session" : "Read-only\nDisconnected"; color: tokens.soft; Layout.fillWidth: true; wrapMode: Text.WordWrap }
                        Item { Layout.fillHeight: true }
                        LabelText { text: browser.sessionState==="active" ? "Close access anytime" : "No folder access"; color: tokens.soft; Layout.fillWidth: true; wrapMode: Text.WordWrap }
                    }
                }
                ColumnLayout {
                    Layout.fillWidth: true; Layout.fillHeight: true; spacing: tokens.space2
                    RowLayout {
                        Layout.fillWidth: true
                        visible: browser.sessionState==="sample"||browser.sessionState==="active"
                        spacing: tokens.space1
                        Flickable {
                            id: tabStrip
                            Layout.fillWidth: true; Layout.preferredHeight: tokens.control
                            clip: true; contentWidth: tabRow.width; contentHeight: height
                            flickableDirection: Flickable.HorizontalFlick
                            function reveal(index) {
                                const item=tabRepeater.itemAt(index)
                                if(!item)return
                                contentX=Math.max(0,Math.min(Math.max(0,contentWidth-width),item.x+item.width>contentX+width?item.x+item.width-width:item.x<contentX?item.x:contentX))
                            }
                            Row {
                                id: tabRow
                                spacing: tokens.space1
                                Repeater {
                                    id: tabRepeater
                                    model: browser.tabTitles
                                    delegate: Action {
                                        required property int index
                                        required property string modelData
                                        width: Math.min(148,Math.max(84,implicitWidth))
                                        text: (index+1)+" · "+modelData
                                        activeChoice: index===browser.activeTab
                                        enabled: win.browseReady
                                        Accessible.name: "Tab "+(index+1)+": "+modelData+(activeChoice?", active":"")
                                        contentItem: Text { text: parent.text; textFormat: Text.PlainText; color: tokens.text; font: parent.font; elide: Text.ElideMiddle; verticalAlignment: Text.AlignVCenter; horizontalAlignment: Text.AlignHCenter }
                                        onClicked: browser.switchTab(index)
                                    }
                                }
                            }
                            Connections { target: browser; function onChanged(){ Qt.callLater(tabStrip.reveal,browser.activeTab) } }
                        }
                        Action { text: "+"; Accessible.name: "New tab"; enabled: win.browseReady&&browser.tabCount<8; onClicked: browser.newTab() }
                        Action { text: "×"; Accessible.name: "Close active tab"; enabled: win.browseReady&&browser.tabCount>1; onClicked: browser.closeTab() }
                    }
                    LabelText { text: browser.location; font.pixelSize: tokens.section; font.bold: true; Layout.fillWidth: true; elide: Text.ElideMiddle }
                    LabelText { visible: browser.sessionState==="active"; text: browser.chosenFolder; color: tokens.brand; Layout.fillWidth: true; wrapMode: Text.WrapAnywhere }
                    ColumnLayout {
                        visible: browser.sessionState==="prepared" || browser.sessionState==="preparing" || browser.sessionState==="approving"
                        Layout.fillWidth: true
                        LabelText { text: "Allow read-only access to this folder?"; font.bold: true; Layout.fillWidth: true; wrapMode: Text.WordWrap }
                        LabelText { text: browser.chosenFolder; Layout.fillWidth: true; wrapMode: Text.WrapAnywhere }
                        LabelText { text: "List, inspect and search filenames for up to 30 minutes. Hidden entries are excluded. No content reading, changes, sharing or saved permission."; Layout.fillWidth: true; wrapMode: Text.WordWrap }
                        RowLayout {
                            Action { text: "Cancel"; onClicked: browser.revokeFolder() }
                            Action { text: "Allow read-only"; enabled: browser.sessionState==="prepared"; onClicked: browser.approveFolder() }
                        }
                    }
                    RowLayout {
                        Layout.fillWidth: true
                        visible: browser.sessionState==="sample" || browser.sessionState==="active"
                        Action { text: "Back"; enabled: browser.canBack&&!browser.busy; onClicked: {query.text="";browser.back()} }
                        Action { text: "Next"; enabled: browser.canForward&&!browser.busy; onClicked: {query.text="";browser.forward()} }
                        Action { text: "Up"; enabled: browser.canUp&&!browser.busy; onClicked: {query.text="";browser.up()} }
                        Item { Layout.fillWidth: true }
                        Action { text: "Refresh"; enabled: !browser.busy; onClicked: {query.text="";browser.refresh()} }
                    }
                    RowLayout {
                        Layout.fillWidth: true
                        visible: browser.sessionState==="sample" || browser.sessionState==="active"
                        TextField {
                            id: query
                            objectName: "fileSearch"
                            Layout.fillWidth: true; implicitHeight: tokens.control; maximumLength: 1024
                            placeholderText: "Search filenames"; color: tokens.text; placeholderTextColor: tokens.soft
                            Accessible.name: "Search filenames"; enabled: !browser.busy
                            background: Rectangle { radius: tokens.radiusSm; color: tokens.surface; border.color: query.activeFocus?tokens.brand:tokens.outlineSoft; border.width: query.activeFocus?2:1 }
                            onAccepted: browser.search(text)
                        }
                        Action { text: "Search"; enabled: !browser.busy; onClicked: browser.search(query.text) }
                    }
                    LabelText { visible: browser.sessionState!=="sample"&&browser.sessionState!=="active"; text: browser.status; color: tokens.soft; Layout.fillWidth: true; wrapMode: Text.WrapAnywhere }
                    RowLayout {
                        Layout.fillWidth: true
                        visible: browser.sessionState==="sample"||browser.sessionState==="active"
                        LabelText { text: browser.status; color: tokens.soft; Layout.fillWidth: true; elide: Text.ElideRight }
                        Action { objectName: "listChoice"; text: "List"; onClicked: { win.gridMode=false; win.focusFiles() } activeChoice: !win.gridMode; Accessible.name: win.gridMode?"List view":"List view (active)" }
                        Action { objectName: "gridChoice"; text: "Grid"; onClicked: { win.gridMode=true; win.focusFiles() } activeChoice: win.gridMode; Accessible.name: win.gridMode?"Grid view (active)":"Grid view" }
                        ComboBox {
                            id: sortControl
                            Layout.preferredWidth: 104; implicitHeight: tokens.control
                            model: ["Name","Size","Type"]
                            currentIndex: ["name","size","type"].indexOf(browser.sortMode)
                            enabled: !browser.busy
                            Accessible.name: "Sort displayed files"
                            onActivated: browser.sort(["name","size","type"][index])
                            contentItem: Text { text: sortControl.displayText; color: tokens.text; font.pixelSize: tokens.support; leftPadding: tokens.space2; rightPadding: 22; verticalAlignment: Text.AlignVCenter; elide: Text.ElideRight }
                            indicator: Text { x: sortControl.width-width-tokens.space2; anchors.verticalCenter: parent.verticalCenter; text: "⌄"; color: tokens.text; font.pixelSize: 18 }
                            background: Rectangle { radius: tokens.radiusSm; color: sortControl.down?tokens.container:tokens.surface; border.color: sortControl.activeFocus?tokens.brand:tokens.outlineSoft; border.width: sortControl.activeFocus?2:1 }

                        }
                    }
                    RowLayout {
                        Layout.fillWidth: true
                        visible: browser.sessionState==="sample"||browser.sessionState==="active"
                        Action { text: "Select shown"; enabled: !browser.busy&&browser.entries.length>browser.selectedIds.length; onClicked: browser.selectShown() }
                        Action { text: "Clear"; enabled: browser.selectedIds.length>0; onClicked: browser.clearSelection(); Accessible.name: "Clear selection" }
                        Action { text: "Focus files"; enabled: win.browseReady && browser.entries.length>0; onClicked: win.focusFiles(); Accessible.name: "Focus file keyboard navigation" }
                        Item { Layout.fillWidth: true }
                    }
                    LabelText { text: "Arrows · Shift+arrows range · Space select · Enter open"; color: tokens.soft; visible: win.browseReady && win.width>850; Layout.fillWidth: true; elide: Text.ElideRight }
                    LabelText { visible: browser.selectedIds.length>0; text: browser.selectionSummary; color: tokens.brand; font.bold: true; Layout.fillWidth: true; wrapMode: Text.WrapAnywhere }
                    ListView {
                        id: fileList
                        activeFocusOnTab: true
                        keyNavigationEnabled: false
                        Accessible.name: "File list keyboard navigation"
                        Keys.onPressed: event => win.handleFileKey(event,false)
                        Connections {
                            target: browser
                            function onSelectionChanged() {
                                if (fileList.visible && fileList.activeFocus && browser.cursorIndex>=0 && browser.cursorIndex<fileList.count)
                                    fileList.positionViewAtIndex(browser.cursorIndex, ListView.Contain)
                            }
                        }
                        objectName: "nativeList"
                        visible: !win.gridMode
                        Layout.fillWidth: true; Layout.fillHeight: true
                        clip: true; spacing: 0
                        model: browser.entries
                        ScrollBar.vertical: ScrollBar {}
                        delegate: Rectangle {
                            id: row
                            required property var modelData
                            required property int index
                            width: fileList.width; height: tokens.control+tokens.space1
                            radius: tokens.radiusSm
                            color: browser.selectedIds.indexOf(modelData.id)>=0 ? tokens.container : tokens.surface
                            Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: tokens.outlineSoft }
                            Rectangle { anchors.left: parent.left; anchors.top: parent.top; anchors.bottom: parent.bottom; width: 3; radius: 2; color: tokens.brand; visible: browser.details.id===row.modelData.id }
                            Rectangle {
                                anchors.fill: parent; radius: tokens.radiusSm; color: "transparent"
                                border.width: 2; border.color: tokens.brand
                                visible: fileList.activeFocus && browser.cursorIndex===row.index
                                z: 2
                            }
                            RowLayout {
                                anchors.fill: parent; anchors.margins: tokens.space1
                                Pick { checked: browser.selectedIds.indexOf(row.modelData.id)>=0; enabled: !browser.busy; Accessible.name: "Select "+row.modelData.path; onClicked: { browser.select(row.modelData.id,checked); win.focusFiles() } }
                                Action {
                                    Layout.fillWidth: true; enabled: !browser.busy
                                    Accessible.name: row.modelData.path
                                    onClicked: {query.text="";browser.open(row.index)}
                                    contentItem: RowLayout {
                                        Image { source: "icons/"+(row.modelData.kind==="directory"?"folder":"file")+(win.dark?"-dark.svg":"-light.svg"); sourceSize.width: 24; sourceSize.height: 24; Layout.preferredWidth: 24; Layout.preferredHeight: 24 }
                                        LabelText { text: row.modelData.name; Layout.fillWidth: true; elide: Text.ElideRight }
                                        LabelText { text: row.modelData.size; color: tokens.soft; visible: win.width>850 }
                                    }
                                    background: Rectangle { radius: tokens.radiusSm; color: parent.hovered?tokens.tonal:"transparent"; border.color: parent.activeFocus?tokens.brand:"transparent"; border.width: 2 }
                                }
                                Action { text: "Info"; Accessible.name: "Details for "+row.modelData.path; enabled: !browser.busy; onClicked: browser.inspect(row.index); background: Rectangle { radius: tokens.radiusSm; color: parent.hovered?tokens.tonal:"transparent"; border.color: parent.activeFocus||browser.details.id===row.modelData.id?tokens.brand:"transparent"; border.width: 2 } }
                            }
                        }
                    }
                    GridView {
                        id: fileGrid
                        activeFocusOnTab: true
                        keyNavigationEnabled: false
                        Accessible.name: "File grid keyboard navigation"
                        Keys.onPressed: event => win.handleFileKey(event,true)
                        Connections {
                            target: browser
                            function onSelectionChanged() {
                                if (fileGrid.visible && fileGrid.activeFocus && browser.cursorIndex>=0 && browser.cursorIndex<fileGrid.count)
                                    fileGrid.positionViewAtIndex(browser.cursorIndex, GridView.Contain)
                            }
                        }
                        objectName: "nativeGrid"
                        visible: win.gridMode
                        Layout.fillWidth: true; Layout.fillHeight: true
                        clip: true; model: browser.entries
                        cellWidth: width/Math.max(1,Math.floor(width/150))
                        cellHeight: 152
                        ScrollBar.vertical: ScrollBar {}
                        delegate: Rectangle {
                            id: tile
                            required property var modelData
                            required property int index
                            width: Math.max(0,fileGrid.cellWidth-tokens.space1); height: fileGrid.cellHeight-tokens.space1
                            color: browser.selectedIds.indexOf(modelData.id)>=0?tokens.container:tokens.surface
                            radius: tokens.radiusSm
                            Rectangle { anchors.left: parent.left; anchors.top: parent.top; anchors.bottom: parent.bottom; width: 3; radius: 2; color: tokens.brand; visible: browser.details.id===tile.modelData.id }
                            Rectangle {
                                anchors.fill: parent; radius: tokens.radiusSm; color: "transparent"
                                border.width: 2; border.color: tokens.brand
                                visible: fileGrid.activeFocus && browser.cursorIndex===tile.index
                                z: 2
                            }
                            ColumnLayout {
                                anchors.fill: parent; anchors.margins: tokens.space1; spacing: 0
                                RowLayout {
                                    Pick { checked: browser.selectedIds.indexOf(tile.modelData.id)>=0; enabled: !browser.busy; Accessible.name: "Select "+tile.modelData.path; onClicked: { browser.select(tile.modelData.id,checked); win.focusFiles() } }
                                    Item { Layout.fillWidth: true }
                                    Action { text: "Info"; enabled: !browser.busy; Accessible.name: "Details for "+tile.modelData.path; onClicked: browser.inspect(tile.index); background: Rectangle { radius: tokens.radiusSm; color: parent.hovered?tokens.tonal:"transparent"; border.color: parent.activeFocus||browser.details.id===tile.modelData.id?tokens.brand:"transparent"; border.width: 2 } }
                                }
                                Action {
                                    Layout.fillWidth: true; Layout.fillHeight: true; enabled: !browser.busy
                                    Accessible.name: tile.modelData.path
                                    onClicked: {query.text="";browser.open(tile.index)}
                                    contentItem: ColumnLayout {
                                        spacing: tokens.space1
                                        Image { source: "icons/"+(tile.modelData.kind==="directory"?"folder":"file")+(win.dark?"-dark.svg":"-light.svg"); Layout.alignment: Qt.AlignHCenter; sourceSize.width: 44; sourceSize.height: 44; Layout.preferredWidth: 44; Layout.preferredHeight: 44 }
                                        LabelText { text: tile.modelData.name; Layout.fillWidth: true; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight }
                                    }
                                    background: Rectangle { radius: tokens.radiusSm; color: parent.hovered?tokens.tonal:"transparent"; border.color: parent.activeFocus?tokens.brand:"transparent"; border.width: 2 }
                                }
                                LabelText { text: tile.modelData.size; color: tokens.soft; Layout.fillWidth: true; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight }
                            }
                        }
                    }
                    LabelText { text: browser.sessionState==="sample" ? "Fictional metadata · local Rust discovery core" : browser.sessionState==="active" ? "Read-only selected folder · no content access" : "No local folder permission"; color: tokens.soft; Layout.fillWidth: true; wrapMode: Text.WordWrap }
                }
                Rectangle {
                    visible: Object.keys(browser.details).length>0
                    Layout.preferredWidth: win.width>850?230:155; Layout.fillHeight: true
                    radius: tokens.radiusSm; color: tokens.canvas
                    ColumnLayout {
                        anchors.fill: parent; anchors.margins: tokens.space3; spacing: tokens.space3
                        Action { text: "Close details"; Layout.fillWidth: true; onClicked: browser.closeDetails() }
                        LabelText { text: browser.details.name||""; font.bold: true; Layout.fillWidth: true; wrapMode: Text.WrapAnywhere }
                        Repeater {
                            model: [{label:"Type",value:browser.details.kind},{label:"Size",value:browser.details.size},{label:"Location",value:browser.details.path}]
                            delegate: ColumnLayout {
                                required property var modelData
                                Layout.fillWidth: true
                                LabelText { text: modelData.label; color: tokens.soft }
                                LabelText { text: modelData.value||""; Layout.fillWidth: true; wrapMode: Text.WrapAnywhere }
                            }
                        }
                        LabelText { text: "Metadata only. No content or integrity check."; color: tokens.soft; Layout.fillWidth: true; wrapMode: Text.WordWrap }
                        Item { Layout.fillHeight: true }
                    }
                }
            }
        }
    }
}
