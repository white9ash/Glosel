'use strict';
const crypto = require('node:crypto');
const fs = require('node:fs');
const net = require('node:net');
const path = require('node:path');

// 与 glosel-core/filter.rs 一致。预览阶段仅在扩展内判断，不传出正文。
function allowIcon(text) {
    const word = text.trim().replace(/^"(.+)"$/s, '$1');
    if (!/(?=\p{L})\P{Script=Han}/u.test(word)) return false;
    if (/^(?:[a-z][a-z0-9+.-]*:\/\/\S+|(?:mailto:)?[^\s@]+@(?:[\p{L}\p{Nd}-]+\.)+[\p{L}\p{Nd}-]+|(?:[\p{L}\p{Nd}-]+\.)+[a-z]{2,63}(?::\d+)?(?:[/?#]\S*)?)$/iu.test(word)) return false;
    if (/[\r\n]/.test(word)) return true;
    if (/^(?:[a-z]:[\\/]|\\|\/(?!\*|\/ )|\.{1,2}[\\/]|~[\\/])/i.test(word)) return false;
    const parts = word.split(/[\\/]/);
    return /[\s()=;]/.test(word) || parts.length === 1 || !parts[0] ||
        (parts.length === 2 && !!parts[1] && !parts[1].includes('.') && !word.includes('\\'));
}

function selectionReader(vscode, subscriptions) {
    const { window, workspace } = vscode;
    let version, lastMouse = 0, selectedEditor;
    const reset = () => { version = undefined; lastMouse = 0; selectedEditor = undefined; };
    subscriptions.push(window.onDidChangeActiveTextEditor(reset),
        window.onDidChangeWindowState(reset),
        window.onDidChangeActiveTerminal(reset),
        workspace.onDidChangeTextDocument(e => {
            if (e.document === window.activeTextEditor?.document) reset();
        }),
        window.onDidChangeTextEditorSelection(e => {
            if (e.textEditor !== window.activeTextEditor) return;
            reset();
            if (!window.state.focused) return;
            selectedEditor = e.textEditor;
            if (e.kind === vscode.TextEditorSelectionChangeKind.Mouse) lastMouse = Date.now();
        }));

    return (mode, expected) => {
        const editor = window.activeTextEditor;
        if (!window.state.focused || !editor || editor !== selectedEditor || editor.selections.length !== 1 ||
            editor.selection.isEmpty || editor.document.isClosed ||
            !['file', 'untitled', 'vscode-remote'].includes(editor.document.uri.scheme)) return;
        const doc = editor.document, range = editor.selection;
        if (mode === 'P' && Date.now() - lastMouse > 1500) return;
        if (!version || version.editor !== editor || version.number !== doc.version ||
            !range.isEqual(version.range)) {
            version = { editor, range, number: doc.version, id: crypto.randomBytes(16) };
        }
        if (mode === 'V' && !version.id.equals(expected)) return;
        if (doc.offsetAt(range.end) - doc.offsetAt(range.start) > 65536) return;
        const text = doc.getText(range);
        if (!text.trim() || Buffer.byteLength(text) > 65536) return;
        if (mode === 'P') return allowIcon(text) ? version.id : undefined;
        return Buffer.concat([version.id, Buffer.from(text)]);
    };
}

// 每个连接只处理一条固定长度请求。先核对当前用户目录中的随机凭据，再访问编辑器。
function serve(socket, secret, read) {
    socket.setTimeout(800, () => socket.destroy());
    socket.on('error', () => socket.destroy());
    const request = Buffer.alloc(49);
    let offset = 0;
    socket.on('data', chunk => {
        if (offset + chunk.length > request.length) return socket.destroy();
        offset += chunk.copy(request, offset);
        if (offset !== request.length) return;
        if (!crypto.timingSafeEqual(request.subarray(0, 32), secret)) return socket.destroy();
        const mode = String.fromCharCode(request[32]);
        if (!['P', 'V', 'H', 'S'].includes(mode)) return socket.destroy();
        try {
            const body = mode === 'S' ? Buffer.from('OK') : read(mode, request.subarray(33));
            const length = Buffer.alloc(4);
            length.writeUInt32LE(body?.length || 0);
            socket.end(body ? Buffer.concat([length, body]) : length);
        } catch { socket.destroy(); }
    });
}

function activate(context) {
    if (process.platform !== 'win32' || !process.env.LOCALAPPDATA) return;
    start(context, require('vscode'), process.env.LOCALAPPDATA);
}

function start(context, vscode, local) {
    const read = selectionReader(vscode, context.subscriptions);
    const secret = crypto.randomBytes(32);
    const directory = path.join(local, 'Glosel', 'VSCode');
    const active = path.join(directory, 'active-v1');
    const pipe = '\\\\.\\pipe\\glosel-vscode-' + process.pid;
    const server = net.createServer(socket => serve(socket, secret, read));
    server.maxConnections = 4;
    server.on('error', () => server.close());
    // 每个扩展宿主有独立的管道。失焦不删除别的窗口刚发布的端点。
    const publish = () => {
        if (!vscode.window.state.focused || !server.listening) return;
        const temp = active + '.' + crypto.randomBytes(12).toString('hex');
        try {
            fs.mkdirSync(directory, { recursive: true });
            const record = Buffer.alloc(40);
            record.writeUInt32LE(process.pid);
            record.writeUInt32LE(Number(process.env.VSCODE_PID || process.ppid), 4);
            secret.copy(record, 8);
            fs.writeFileSync(temp, record, { flag: 'wx', mode: 0o600 });
            fs.renameSync(temp, active);
        } catch { /* 不可写时保持断开，不打印用户路径。 */ }
    };
    context.subscriptions.push(vscode.window.onDidChangeWindowState(publish), {
        dispose() { server.close(); secret.fill(0); }
    });
    return server.listen(pipe, publish);
}

module.exports = { activate, start, selectionReader, serve, allowIcon };
