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
    GcTokens { id: tokens; dark: win.dark }
    color: tokens.canvas
    FolderDialog {
        id: chooser
        title: "Choose a folder for read-only access"
        onAccepted: { query.text=""; browser.prepareFolder(selectedFolder) }
    }
    component Action: Button {
        id: control
        implicitHeight: tokens.control
        padding: tokens.space3
        font.pixelSize: tokens.support
        contentItem: Text { text: control.text; color: control.enabled ? tokens.text : tokens.soft; horizontalAlignment: Text.AlignHCenter; verticalAlignment: Text.AlignVCenter; font: control.font }
        background: Rectangle { radius: tokens.radiusSm; color: control.down ? tokens.container : control.hovered ? tokens.tonal : tokens.surface; border.color: control.activeFocus ? tokens.brand : tokens.outlineSoft; border.width: control.activeFocus ? 2 : 1 }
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
                Rectangle { width: 44; height: 44; radius: tokens.radiusSm; color: tokens.container
                    Image { anchors.centerIn: parent; width: 24; height: 24; source: win.dark ? "icons/folder-dark.svg" : "icons/folder-light.svg" }
                }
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
                            Layout.fillWidth: true; implicitHeight: tokens.control; maximumLength: 1024
                            placeholderText: "Search filenames"; color: tokens.text; placeholderTextColor: tokens.soft
                            Accessible.name: "Search filenames"; enabled: !browser.busy
                            background: Rectangle { radius: tokens.radiusSm; color: tokens.surface; border.color: query.activeFocus?tokens.brand:tokens.outlineSoft; border.width: query.activeFocus?2:1 }
                            onAccepted: browser.search(text)
                        }
                        Action { text: "Search"; enabled: !browser.busy; onClicked: browser.search(query.text) }
                    }
                    LabelText { text: browser.status; color: tokens.soft; Layout.fillWidth: true; Accessible.name: text }
                    ListView {
                        id: fileList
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
                            color: browser.details.id===modelData.id?tokens.tonal:tokens.surface
                            Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: tokens.outlineSoft }
                            RowLayout {
                                anchors.fill: parent; anchors.margins: tokens.space1
                                Action {
                                    Layout.fillWidth: true; enabled: !browser.busy
                                    Accessible.name: modelData.name
                                    onClicked: {query.text="";browser.open(row.index)}
                                    contentItem: RowLayout {
                                        Image { source: "icons/"+(row.modelData.kind==="directory"?"folder":"file")+(win.dark?"-dark.svg":"-light.svg"); Layout.preferredWidth: 24; Layout.preferredHeight: 24 }
                                        LabelText { text: row.modelData.name; Layout.fillWidth: true; elide: Text.ElideRight }
                                        LabelText { text: row.modelData.size; color: tokens.soft; visible: win.width>850 }
                                    }
                                    background: Rectangle { radius: tokens.radiusSm; color: parent.hovered?tokens.tonal:"transparent"; border.color: parent.activeFocus?tokens.brand:"transparent"; border.width: 2 }
                                }
                                Action { text: "Info"; Accessible.name: "Details for "+row.modelData.path; enabled: !browser.busy; onClicked: browser.inspect(row.index); background: Rectangle { radius: tokens.radiusSm; color: parent.hovered?tokens.tonal:tokens.surface; border.color: parent.activeFocus?tokens.brand:"transparent"; border.width: 2 } }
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
