'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const {EventEmitter} = require('node:events');
const {selectionReader, serve, allowIcon} = require('./extension');

function fixture() {
    const listeners = {};
    const event = key => cb => {listeners[key] = cb;};
    const document = {
        version: 1, uri: {scheme: 'file'}, value: 'GloselAlpha',
        getText(range) { assert.equal(range, editor.selection); return this.value; },
        offsetAt(p) {return p;}
    };
    const range = {isEmpty:false, start:0, end:11, isEqual(other){return this === other;}};
    const editor = {selection:range, selections:[range], document};
    const window = { activeTextEditor: editor, state:{focused:true},
        onDidChangeWindowState:event('focus'), onDidChangeActiveTextEditor:event('switch'),
        onDidChangeActiveTerminal:event('terminal'), onDidChangeTextEditorSelection:event('change') };
    const vscode = {window, workspace:{onDidChangeTextDocument:event('document')},
        TextEditorSelectionChangeKind:{Mouse:2}};
    const read = selectionReader(vscode, []);
    const mouse = () => listeners.change({textEditor:editor,kind:2});
    return {vscode, window, editor, document, mouse, listeners, read};
}

test('首次双击只发送版本，点击复核，等长改选令旧版本失效', () => {
    const {read, document, mouse, listeners} = fixture();
    assert.equal(read('P'), undefined);
    mouse();
    const id = read('P');
    assert.equal(id.length,16);
    assert.equal(read('V', id).subarray(16).toString(), 'GloselAlpha');
    document.value='GloselBravo';
    mouse();
    assert.equal(read('V',id), undefined);
    const next = read('P');
    assert.notDeepEqual(id,next);
    assert.equal(read('H').subarray(16).toString(), 'GloselBravo');
    listeners.document({document});
    assert.equal(read('V',next), undefined);
});

test('失焦、空白、多个选区和超长正文均不提供文本', () => {
    const {read, document, editor, window, mouse, listeners} = fixture();
    assert.equal(read("H"), undefined);
    window.state.focused = false;
    assert.equal(read('H'), undefined);
    window.state.focused = true;
    mouse();
    editor.selection.isEmpty=true;
    assert.equal(read('H'), undefined);
    editor.selection.isEmpty=false;
    editor.selections.push(editor.selection);
    assert.equal(read('H'), undefined);
    editor.selections.pop();
    for (const invalid of ['  \n','汉'.repeat(30000)]) {
        document.value = invalid;
        assert.equal(read('H'), undefined);
    }
    document.value = '  选区🦀\r\nsecond';
    assert.equal(read('H').subarray(16).toString(),document.value);
    listeners.terminal();
    assert.equal(read('H'),undefined);
    mouse();
    document.uri.scheme = 'output';
    assert.equal(read('H'),undefined);
});

test('自动图标过滤独立于快捷键', () => {
    for (const s of ['纯中文', '1.23', '🦀', 'https://example.org', 'a@b.com', 'C:\\Tools']) {
        assert.equal(allowIcon(s),false);
    }
    for (const s of ['Hello', 'and/or', '中英混合 test', 'see example.org']) assert.equal(allowIcon(s),true);
    const {read, document, mouse} = fixture();
    mouse();
    document.value='中文';
    assert.equal(read('P'), undefined);
    assert.equal(read('H').subarray(16).toString(),'中文');
});

test('凭据错误、超长帧和状态探活不会访问编辑器，支持分段请求', () => {
    let reads=0;
    const send = (mode, key, length=49) => {
        const socket = new EventEmitter();
        socket.end=b => { socket.body=b; };
        socket.destroy=()=>{};
        socket.setTimeout=()=>{};
        serve(socket,Buffer.alloc(32,7),()=>{reads++;return Buffer.alloc(16);});
        const data=Buffer.alloc(length,key);
        data[32]=mode.charCodeAt(0);
        socket.emit('data',data.subarray(0,10));
        socket.emit('data',data.subarray(10));
        return socket.body;
    };
    assert.equal(send('H',3),undefined);
    assert.equal(send('H',7,50),undefined);
    assert.equal(send('X',7),undefined);
    assert.equal(send('S',7).subarray(4).toString(),'OK');
    assert.equal(reads,0);
    assert.equal(send('P',7).readUInt32LE(),16);
    assert.equal(reads,1);
});

test('Windows 实际管道只向通过凭据校验的客户端返回当前选区', {
    skip: process.platform !== 'win32', timeout: 5000
}, async t => {
    const fs = require('node:fs');
    const path = require('node:path');
    const net = require('node:net');
    const {once} = require('node:events');
    const {vscode, mouse, window} = fixture();
    const root = fs.mkdtempSync(path.join(require('node:os').tmpdir(), 'glosel-vscode-'));
    const context = {subscriptions: []};
    const server = require('./extension').start(context, vscode, root);
    t.after(() => {
        context.subscriptions.at(-1).dispose();
        fs.unlinkSync(path.join(root,'Glosel','VSCode','active-v1'));
        fs.rmdirSync(path.join(root,'Glosel','VSCode'));
        fs.rmdirSync(path.join(root,'Glosel'));
        fs.rmdirSync(root);
    });
    await once(server,'listening');
    const record = fs.readFileSync(path.join(root,'Glosel','VSCode','active-v1'));
    assert.equal(record.length,40);
    const exchange = async (mode, version=Buffer.alloc(16)) => {
        const socket = net.createConnection('\\\\.\\pipe\\glosel-vscode-' + record.readUInt32LE());
        await once(socket,'connect');
        socket.write(Buffer.concat([record.subarray(8), Buffer.from(mode), version]));
        const chunks=[];
        for await (const data of socket) chunks.push(data);
        const bytes = Buffer.concat(chunks);
        assert.equal(bytes.readUInt32LE(), bytes.length-4);
        return bytes.subarray(4);
    };
    assert.equal((await exchange('S')).toString(),'OK');
    mouse();
    const id = await exchange('P');
    assert.equal(id.length,16);
    assert.equal((await exchange('V',id)).subarray(16).toString(),'GloselAlpha');
    window.state.focused=false;
    assert.equal((await exchange('H')).length,0);
});
