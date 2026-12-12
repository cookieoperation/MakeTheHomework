// Make The Homework — GNOME Shell top panel indicator.
//
// The GTK app writes a small JSON summary to
// ~/.local/share/makethehomework/panel.json whenever homework changes. This
// extension watches that file and renders the upcoming assignments in the
// GNOME top panel. Actions are forwarded to the app over its exported
// org.gtk.Actions D-Bus interface, which also starts the app on demand.

import GObject from 'gi://GObject';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';
import Clutter from 'gi://Clutter';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';
import * as PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const APP_ID = 'com.flynn.MakeTheHomeWork';
const DATA_PATH = GLib.build_filenamev([
    GLib.get_user_data_dir(),
    'makethehomework',
    'panel.json',
]);

const HomeworkIndicator = GObject.registerClass(
class HomeworkIndicator extends PanelMenu.Button {
    _init() {
        super._init(0.0, 'Make The Homework', false);

        this._panelBox = new St.BoxLayout({
            style_class: 'mthw-panel-box',
            y_align: Clutter.ActorAlign.CENTER,
        });
        this._icon = new St.Icon({
            icon_name: 'x-office-calendar-symbolic',
            style_class: 'system-status-icon',
        });
        this._badge = new St.Label({
            text: '',
            visible: false,
            y_align: Clutter.ActorAlign.CENTER,
            style_class: 'mthw-panel-label',
        });
        this._panelBox.add_child(this._icon);
        this._panelBox.add_child(this._badge);
        this.add_child(this._panelBox);

        this._section = new PopupMenu.PopupMenuSection();
        this.menu.addMenuItem(this._section);

        this._file = Gio.File.new_for_path(DATA_PATH);
        this._monitor = null;
        this._monitorId = 0;
        try {
            this._monitor = this._file.monitor_file(Gio.FileMonitorFlags.NONE, null);
            this._monitorId = this._monitor.connect('changed', () => this._load());
        } catch (error) {
            logError(error, 'Make The Homework: could not watch the panel summary');
        }

        this._load();

        this._timer = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, 60, () => {
            this._load();
            return GLib.SOURCE_CONTINUE;
        });
    }

    _load() {
        let data = {count: 0, due_soon: 0, items: []};
        try {
            const [ok, contents] = this._file.load_contents(null);
            if (ok)
                data = JSON.parse(new TextDecoder('utf-8').decode(contents));
        } catch (error) {
            // The file does not exist until the app has saved something.
        }

        if (!Array.isArray(data.items))
            data.items = [];

        this._render(data);
    }

    _render(data) {
        const today = new Date();
        today.setHours(0, 0, 0, 0);

        const items = data.items
            .map(item => {
                const due = new Date(`${item.due}T00:00:00`);
                const diff = Math.round((due - today) / 86400000);
                return {...item, _diff: diff};
            })
            .filter(item => !Number.isNaN(item._diff))
            .sort((a, b) => a._diff - b._diff);

        const dueSoon = items.filter(item => item._diff <= 1).length;
        this._updatePanel(items.length, dueSoon);

        this._section.removeAll();

        const header = new PopupMenu.PopupMenuItem('Upcoming homework');
        header.reactive = false;
        header.add_style_class_name('mthw-section-header');
        this._section.addMenuItem(header);

        if (items.length === 0) {
            const empty = new PopupMenu.PopupMenuItem('Nothing due. Nice work!');
            empty.reactive = false;
            empty.add_style_class_name('mthw-empty');
            this._section.addMenuItem(empty);
        } else {
            for (const item of items.slice(0, 8))
                this._addItem(item);

            if (items.length > 8) {
                const more = new PopupMenu.PopupMenuItem(`+${items.length - 8} more`);
                more.reactive = false;
                this._section.addMenuItem(more);
            }
        }

        this._section.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());

        const add = new PopupMenu.PopupMenuItem('Add homework');
        add.connect('activate', () => this._callAction('new'));
        this._section.addMenuItem(add);

        const open = new PopupMenu.PopupMenuItem('Open Make The Homework');
        open.connect('activate', () => this._callAction('show'));
        this._section.addMenuItem(open);
    }

    _addItem(item) {
        const menuItem = new PopupMenu.PopupBaseMenuItem({reactive: true});

        const row = new St.BoxLayout({
            x_expand: true,
            style_class: 'mthw-item',
        });
        const text = new St.BoxLayout({
            vertical: true,
            x_expand: true,
        });

        const title = new St.Label({
            text: item.title ?? 'Untitled',
            style_class: 'mthw-title',
        });
        const meta = new St.Label({
            text: `${item.class ?? ''} · ${item.meta ?? ''}`,
            style_class: 'mthw-meta',
        });
        const due = new St.Label({
            text: this._dueText(item),
            style_class: 'mthw-due',
        });
        if (item._diff <= 1)
            due.add_style_class_name('mthw-urgent');

        text.add_child(title);
        text.add_child(meta);
        text.add_child(due);
        row.add_child(text);

        const done = new St.Button({
            style_class: 'mthw-done',
            can_focus: true,
            child: new St.Icon({
                icon_name: 'object-select-symbolic',
                style_class: 'popup-menu-icon',
            }),
        });
        done.connect('clicked', () => this._callAction('mark-done', item.id));
        row.add_child(done);

        menuItem.add_child(row);
        menuItem.connect('activate', () => this._callAction('show'));
        this._section.addMenuItem(menuItem);
    }

    _dueText(item) {
        const diff = item._diff;
        if (diff < 0)
            return `${-diff} day${diff === -1 ? '' : 's'} overdue`;
        if (diff === 0)
            return 'Due today';
        if (diff === 1)
            return 'Due tomorrow';

        const date = new Date(`${item.due}T00:00:00`);
        const formatted = date.toLocaleDateString(undefined, {
            weekday: 'short',
            month: 'short',
            day: 'numeric',
        });
        if (diff < 7)
            return `Due in ${diff} days · ${formatted}`;
        return `Due ${formatted}`;
    }

    _updatePanel(total, dueSoon) {
        this._badge.text = total > 0 ? `${total}` : '';
        this._badge.visible = total > 0;

        if (dueSoon > 0) {
            this._icon.add_style_class_name('mthw-urgent');
            this._badge.add_style_class_name('mthw-urgent');
        } else {
            this._icon.remove_style_class_name('mthw-urgent');
            this._badge.remove_style_class_name('mthw-urgent');
        }

        this.accessible_name = total > 0
            ? `Make The Homework, ${total} active, ${dueSoon} due soon`
            : 'Make The Homework, nothing due';
    }

    _callAction(name, id = null) {
        try {
            const target = id === null ? [] : [new GLib.Variant('s', id)];
            const parameters = new GLib.Variant('(sava{sv})', [name, target, {}]);

            Gio.DBus.session.call(
                APP_ID,
                `/${APP_ID.replaceAll('.', '/')}`,
                'org.gtk.Actions',
                'Activate',
                parameters,
                null,
                Gio.DBusCallFlags.NONE,
                -1,
                null,
                (connection, result) => {
                    try {
                        connection.call_finish(result);
                    } catch (error) {
                        logError(error, `Make The Homework: action ${name} failed`);
                    }
                }
            );
        } catch (error) {
            logError(error, `Make The Homework: could not call ${name}`);
        }
    }

    destroy() {
        if (this._monitor) {
            if (this._monitorId)
                this._monitor.disconnect(this._monitorId);
            this._monitor.cancel();
            this._monitor = null;
            this._monitorId = 0;
        }
        if (this._timer) {
            GLib.source_remove(this._timer);
            this._timer = 0;
        }
        super.destroy();
    }
});

export default class MakeTheHomeworkExtension extends Extension {
    enable() {
        this._indicator = new HomeworkIndicator();
        Main.panel.addToStatusArea(this.uuid, this._indicator);
    }

    disable() {
        this._indicator?.destroy();
        this._indicator = null;
    }
}
