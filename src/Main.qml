// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 salman-farooq-sh

import QtQuick
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard
import hapticpad

Kirigami.ApplicationWindow {
    title: "Haptic Touchpad"
    width: Kirigami.Units.gridUnit * 28
    height: Kirigami.Units.gridUnit * 32

    Touchpad {
        id: touchpad
        Component.onCompleted: run("status")
    }

    component Toggle: FormCard.FormSwitchDelegate {
        id: toggle

        required property string key
        required property string value

        checked: value === "on"
        onToggled: touchpad.run("set " + key + "=" + (checked ? "on" : "off"))
        // Screen readers flip the switch without sending toggled().
        Accessible.onToggleAction: toggled()
        Accessible.onPressAction: toggled()

        // Go back to the real value after a failed change.
        Connections {
            target: touchpad
            function onChanged() {
                toggle.checked = Qt.binding(() => toggle.value === "on");
            }
        }
    }

    // Shows an empty box if the touchpad uses a value that is not in the list.
    component Choice: FormCard.FormComboBoxDelegate {
        id: choice

        required property string key
        required property string value
        required property var values

        currentIndex: values.indexOf(value)
        onActivated: index => touchpad.run("set " + key + "=" + values[index])

        Connections {
            target: touchpad
            function onChanged() {
                choice.currentIndex = Qt.binding(() => choice.values.indexOf(choice.value));
            }
        }
    }

    pageStack.initialPage: FormCard.FormCardPage {
        title: touchpad.model || "Haptic Touchpad"

        actions: Kirigami.Action {
            text: "Reset"
            icon.name: "edit-reset"
            enabled: touchpad.model !== ""
            onTriggered: touchpad.run("reset")
        }

        header: Kirigami.InlineMessage {
            position: Kirigami.InlineMessage.Position.Header
            type: Kirigami.MessageType.Error
            text: touchpad.error
            visible: touchpad.error !== ""
        }

        FormCard.FormHeader {
            title: "Touchpad"
        }

        FormCard.FormCard {
            enabled: touchpad.model !== ""

            Toggle {
                text: "Click vibration"
                key: "vibration"
                value: touchpad.vibration
            }

            Choice {
                text: "Vibration level"
                key: "level"
                value: touchpad.level
                values: ["default", "0", "1", "2", "3", "4"]
                model: ["Default", "0", "1", "2", "3", "4"]
            }

            Choice {
                text: "Click force"
                description: "How hard to press for a click"
                key: "force"
                value: touchpad.force
                values: ["low", "medium", "high"]
                model: ["Low", "Medium", "High"]
            }
        }

        FormCard.FormHeader {
            title: "TrackPoint buttons"
        }

        FormCard.FormCard {
            enabled: touchpad.model !== ""

            Toggle {
                text: "Use the top of the touchpad as buttons"
                key: "buttons"
                value: touchpad.buttons
            }

            Choice {
                text: "Button force"
                description: "How hard to press the buttons"
                key: "button-force"
                value: touchpad.buttonForce
                values: ["low", "medium", "high"]
                model: ["Low", "Medium", "High"]
            }
        }
    }
}
