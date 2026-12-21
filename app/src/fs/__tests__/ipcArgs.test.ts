import { readFileSync } from 'node:fs';
import { TauriLabnoteFs } from '../tauriLabnoteFs';
import { createVault, openVault, restoreVault } from '../../vault/useVault';
import { fetchTree } from '../../tree/useTree';
import { fetchAppVersion } from '../../appVersion';
import { indexBodies, rebuildIndex, removeNote, searchNotes, searchNotesIn, upsertNote } from '../../search/indexApi';
import { loadVaultSettings, saveVaultSettings } from '../../labnote/settings';
import { listVaultImages, readVaultBytes, readVaultImage, vaultCreatedTimes, writeScanImage, writeVaultAttachment, writeVaultImage } from '../vaultImage';
import { fileInfo, openWithDefaultApp, revealInFolder } from '../vaultOpen';
import { clearLinkJournal, readLinkJournal, writeLinkJournalHeader, writeLinkJournalNote } from '../../links/journalIpc';
import { offerPluginLlmKey } from '../../integrations/importLlmKey';
import * as net from '../../integrations/netIpc';
import * as gh from '../../integrations/githubIpc';
import { deleteImportedFile, importConnectionsBytes, importConnectionsFile } from '../../integrations/importFile';
import { openInBrowser } from '../../labnote/print/openInBrowser';
import * as scan from '../../labnote/scan/scanIpc';
import * as mcp from '../../labnote/mcp/mcpIpc';
import { readClipboardLink } from '../../partbank/clipboardIpc';
import { partbankRead } from '../../labservices/ipc';
import { DEFAULT_PREFS, readUiPrefs, writeUiPrefs } from '../../ui/layoutStore';
import { writeUiHandoff } from '../../update/handoff';
import { skillInstall, skillSaveAs, skillStatus } from '../../labnote/skill/skillIpc';
import { scholarIpcFor } from '../../integrations/scholar/ipc';
import * as history from '../../assistant/history';
import * as assistantConfig from '../../assistant/config';
import { webIpcFor } from '../../assistant/web/ipc';
import * as skins from '../../assistant/skins/store';
import * as skinDraft from '../../assistant/skins/skinDraft';
import * as gallery from '../../assistant/skins/gallery';

// 공유 픽스처. Rust 쪽 src-tauri/tests/ipc.rs 가 같은 파일을 읽어 커맨드가 이 이름을 받는지 본다.
const fixture: Record<string, string[]> = JSON.parse(
  readFileSync('src-tauri/tests/ipc-args.json', 'utf-8'),
);

/**
 * 픽스처에는 있지만 아직 TypeScript 래퍼가 없는 커맨드. SP6 Task 11 이 netIpc.ts 래퍼로 비웠다.
 * 래퍼가 생긴 커맨드를 여기 남겨 두면(또는 픽스처에 없는 이름을 두면) 마지막 테스트가 실패한다.
 * SP7 Part B: 스캔 폴더 커맨드 아홉 개는 Task 18 이 scanIpc.ts 래퍼로 비웠다.
 * SP7 Part C 의 mcp_* 커맨드 아홉은 Task 36 의 mcpIpc.ts 래퍼로 비웠다.
 * MCP 클라이언트 커맨드 여덟 개(Task 5a, Rust)는 Task 5b 의 netIpc.ts 래퍼가 비웠다.
 * 문헌 검색 커맨드 두 개(Task 11, Rust)는 Task 13 의 scholar/ipc.ts 래퍼가 비웠다.
 * feat/github-upload: github_* 커맨드 열여덟은 Task 11 의 githubIpc.ts 래퍼로 비웠다.
 * 어시스턴트의 읽기 전용 partbank 도구용 partbank_read(Rust)는 labservices/ipc.ts 의 partbankRead 래퍼로 비웠다.
 * 데스크톱 펫 커맨드 열두 개(pet_*)는 이 하네스의 래퍼가 아니라 src/pet/petIpc.ts 와 mainIpc.ts 의 일반 invoke 로 부른다. 인자 이름은 pet/__tests__/PetApp.test.tsx 가 같은 픽스처로 맞춘다.
 */
const PENDING_TS_WRAPPERS: readonly string[] = [
  'pet_start',
  'pet_close',
  'pet_geometry',
  'pet_set_layout',
  'pet_hide',
  'pet_open_main',
  'pet_quiet_get',
  'pet_quiet_set',
  'pet_panel_size',
  'pet_start_failed',
  'pet_subscribe',
  'pet_relay',
  'pet_to_main',
];

/**
 * 실제로 보낸 커맨드별 인자 이름(정렬)을 기록하는 가짜 invoke.
 * 본문이 원시 바이트(Uint8Array)면 인자 이름 대신 헤더 이름을 기록한다.
 */
function recorder() {
  const sent = new Map<string, string[]>();
  const headers = new Map<string, Record<string, string>>();
  const invoke = async (
    cmd: string,
    args?: Record<string, unknown> | Uint8Array,
    options?: { headers?: Record<string, string> },
  ) => {
    if (args instanceof Uint8Array) {
      sent.set(cmd, Object.keys(options?.headers ?? {}).sort());
      headers.set(cmd, options?.headers ?? {});
    } else {
      sent.set(cmd, Object.keys(args ?? {}).sort());
    }
    if (cmd === 'vault_write_image') return 'exp/images/p.png';
    if (cmd === 'vault_write_attachment') return 'exp/resources/plate.csv';
    if (cmd === 'scan_write_image') return 'e/images/scans/LN-7K3M9QX2_u1_p1_20261015.jpg';
    if (cmd === 'vault_modify') return { kind: 'ok' };
    if (cmd === 'vault_read') return 'old';
    if (cmd === 'vault_list' || cmd === 'search') return [];
    if (cmd === 'vault_exists') return true;
    if (cmd === 'settings_import_plugin') return '{}';
    if (cmd === 'settings_plugin_llm_key') return true;
    if (cmd === 'integration_import_pick') return null;
    if (cmd === 'integration_import_bytes') return { status: 'refused', reason: 'wrongType' };
    if (cmd === 'integration_import_delete') return 'gone';
    if (cmd === 'vault_read_image' || cmd === 'vault_read_bytes') return new ArrayBuffer(0);
    if (cmd === 'vault_list_images') return [];
    if (cmd === 'vault_created_times') return [null];
    if (cmd === 'slack_call') return { status: 200, json: { ok: true } };
    if (cmd === 'slack_download') return new ArrayBuffer(0);
    if (cmd === 'scan_folder_list') return [];
    if (cmd === 'scan_folder_prune_baseline') return ['a|1|2'];
    if (cmd === 'scan_folder_read') return new ArrayBuffer(0);
    if (cmd === 'scan_folder_move') return 'labnote-processed/a.jpg';
    if (cmd === 'index_bodies') return { items: [], next: null };
    if (cmd === 'vault_open' || cmd === 'vault_create' || cmd === 'vault_current') return { root: 'D:\\lab', name: 'lab', hasObsidianConfig: false };
    return null;
  };
  return { sent, headers, invoke: invoke as never };
}

describe('IPC 인자 이름 계약', () => {
  it('TypeScript 가 보내는 인자 이름이 공유 픽스처와 정확히 같다', async () => {
    const r = recorder();
    const fs = new TauriLabnoteFs(r.invoke);
    await fs.read('a.md');
    await fs.write('a.md', 'x');
    await fs.modify('a.md', (d) => d + '!');
    await fs.exists('a.md');
    await fs.mkdir('d');
    await fs.list('d');
    await fs.remove('a.md');
    await fs.rmdir('d');
    await fs.rename('a.md', 'b.md');
    await fs.trash('a.md');
    await fetchTree(r.invoke);
    await restoreVault(r.invoke);
    await fetchAppVersion(r.invoke);
    await rebuildIndex(r.invoke);
    await upsertNote('a.md', r.invoke);
    await removeNote('a.md', r.invoke);
    await searchNotes('q', 10, r.invoke);
    await searchNotesIn('q', 'labnote/001_A', 10, r.invoke);
    await indexBodies(null, 1, r.invoke);
    await openVault(r.invoke, 'D:\\lab');
    await createVault(r.invoke, 'D:\\lab');
    const { settings } = await loadVaultSettings(r.invoke);
    await saveVaultSettings(settings, r.invoke);
    await offerPluginLlmKey({ confirm: async () => true, notify: () => undefined }, r.invoke);
    expect(await readVaultImage('a.png', r.invoke)).toBeInstanceOf(ArrayBuffer);
    expect(await readVaultBytes('a.csv', r.invoke)).toBeInstanceOf(ArrayBuffer);
    expect(await listVaultImages(r.invoke)).toEqual([]);
    await openWithDefaultApp('a.pdf', r.invoke);
    await revealInFolder('a.pdf', r.invoke);
    await fileInfo('a.pdf', r.invoke);
    expect(await writeVaultImage('exp/images', 'p.png', new Uint8Array([1]), r.invoke)).toBe('exp/images/p.png');
    expect(await writeVaultAttachment('exp/resources', 'plate.csv', new Uint8Array([1]), r.invoke)).toBe('exp/resources/plate.csv');
    expect(await writeScanImage('e/images/scans', 'LN-7K3M9QX2_u1_p1_20261015.jpg', new Uint8Array([1]), r.invoke)).toBe(
      'e/images/scans/LN-7K3M9QX2_u1_p1_20261015.jpg',
    );
    expect(await vaultCreatedTimes(['a.md'], r.invoke)).toEqual([null]);
    await openInBrowser('note', 'LN-7K3M9QX2', '<p>', r.invoke);
    expect(await readLinkJournal(r.invoke)).toBeNull();
    await writeLinkJournalHeader('{}', r.invoke);
    await writeLinkJournalNote(0, '{}', r.invoke);
    await clearLinkJournal(r.invoke);
    // SP6 net 커맨드: 래퍼마다 한 번씩
    await net.secretStatus(r.invoke);
    await net.setSecret('partbankWeb', 'v', r.invoke);
    await net.clearSecret('partbankWeb', r.invoke);
    expect(await importConnectionsFile('Choose', r.invoke)).toBeNull();
    await importConnectionsBytes('conn.env', new Uint8Array([1]), r.invoke);
    await deleteImportedFile(false, r.invoke);
    await net.partbankRequest({ connection: 'web', method: 'GET', path: '/auth/me' }, r.invoke);
    await net.partbankProbe({ connection: 'desktop', url: 'http://127.0.0.1:47830' }, r.invoke);
    const pending = new AbortController();
    const chat = net.llmChat({ provider: 'openai', body: {}, signal: pending.signal }, r.invoke);
    pending.abort(); // 아직 끝나지 않은 요청을 취소하면 net_cancel 이 간다
    await chat.catch(() => undefined);
    await net.llmProbe({ provider: 'ollama', endpoint: 'http://127.0.0.1:11434', model: 'm' }, r.invoke);
    await net.llmChatStream({ provider: 'openai', body: {}, onFrame: () => undefined }, r.invoke, (async () => () => undefined) as unknown as net.ListenFn).catch(() => undefined);
    await net.bfwRequest({ path: '/api/auth/me' }, r.invoke);
    await partbankRead({ method: 'GET', path: '/groups/' }, r.invoke);
    await net.bfwProbe({ connection: 'server' }, r.invoke);
    await net.bfwBase(r.invoke);
    const listen = (async () => () => undefined) as unknown as net.ListenFn;
    await net.bfwGenerateNotes({ design: {}, language: 'ko', perWorkflow: false, onProgress: () => undefined }, r.invoke, listen);
    await net.partbankCatalogList(r.invoke);
    await net.partbankCatalogRead('a.json', r.invoke);
    await net.partbankCatalogWrite('a.json', '{}', r.invoke);
    await net.integrationStateRead('partbankUsage', r.invoke);
    await net.integrationStateWrite('partbankUsage', '{}', r.invoke);
    // SP7 Part B Slack 커맨드
    await net.slackCall({ method: 'authTest' }, r.invoke);
    expect(await net.slackDownload({ url: 'https://files.slack.com/files-pri/T1-F1/a.png' }, r.invoke)).toBeInstanceOf(ArrayBuffer);
    // SP7 Part B 스캔 폴더 커맨드: 래퍼마다 한 번씩
    await scan.scanFolderChoose(r.invoke);
    await scan.scanFolderClear(r.invoke);
    await scan.scanFolderSetMode('shared', r.invoke);
    await scan.scanFolderStatus(r.invoke);
    expect(await scan.scanFolderList(r.invoke)).toEqual([]);
    expect(await scan.scanFolderPruneBaseline(['a|1|2'], r.invoke)).toEqual(['a|1|2']);
    expect(await scan.scanFolderRead('a.jpg', r.invoke)).toBeInstanceOf(ArrayBuffer);
    expect(await scan.scanFolderMove('a.jpg', 'processed', r.invoke)).toBe('labnote-processed/a.jpg');
    await scan.scanFolderWatch(r.invoke);
    // SP7 Part C MCP 커맨드: 래퍼마다 한 번씩
    await mcp.mcpTokenStatus(r.invoke);
    await mcp.mcpTokenRegenerate(r.invoke);
    await mcp.mcpTokenCopy(r.invoke);
    await mcp.mcpStart(3987, [{ name: 'read_section', description: 'd', inputSchema: {}, mutates: false }], r.invoke);
    await mcp.mcpStop(r.invoke);
    await mcp.mcpStatus(r.invoke);
    await mcp.mcpClaim('c1', r.invoke);
    await mcp.mcpReply('c1', { kind: 'noReply' }, r.invoke);
    await mcp.mcpDrain(r.invoke);
    await readClipboardLink(r.invoke);
    expect(await readUiPrefs(r.invoke)).toEqual(DEFAULT_PREFS);
    await writeUiPrefs({ ...DEFAULT_PREFS }, r.invoke);
    await writeUiHandoff({ length: 0, key: () => null, getItem: () => null } as unknown as Storage, r.invoke);
    // SKILL.md 설치: 내용이나 경로는 보내지 않는다
    await skillStatus(r.invoke);
    await skillInstall(false, r.invoke);
    await skillSaveAs(r.invoke);
    // MCP 클라이언트 커맨드(Task 5b): 래퍼마다 한 번씩. 토큰은 Rust 로만 간다.
    await net.mcpClientSecretSet('0a1b2c3d', 'test-token-123', r.invoke);
    await net.mcpClientSecretClear('0a1b2c3d', r.invoke);
    await net.mcpClientSecretStatus(r.invoke);
    await net.mcpClientConnect('0a1b2c3d', r.invoke);
    await net.mcpClientCall('0a1b2c3d', 'search', { q: 'x' }, undefined, r.invoke);
    await net.mcpClientDisconnect('0a1b2c3d', r.invoke);
    await net.mcpClientForget('0a1b2c3d', r.invoke);
    await net.mcpClientToolsCached(r.invoke);
    // 문헌 검색(Task 13): 인자 이름은 늘 다 보낸다(빈 값은 undefined).
    const scholar = scholarIpcFor(r.invoke);
    await scholar.search('pubmed', 'crispr', undefined, undefined);
    await scholar.get('pubmed', '123');
    // 도우미 대화 기록(assistant Task 8): 폴더와 토큰과 문서만. 루트·키·경로는 보내지 않는다.
    await history.readHistory('001_Exp', r.invoke);
    await history.writeHistory('001_Exp', 'a'.repeat(32), history.emptyHistory('001_Exp'), r.invoke);
    await history.clearHistory('001_Exp', r.invoke);
    await history.clearAllHistory(r.invoke);
    await history.historyStats(r.invoke);
    // 이 PC 의 assistant.json 과 웹 검색(assistant Task 12): 검색 주소는 보내지 않는다(Rust 가 읽는다).
    await assistantConfig.readAssistantConfig(r.invoke);
    await assistantConfig.writeAssistantConfig({ searxngUrl: 'https://s.example' }, r.invoke);
    await assistantConfig.probeWebSearch('https://s.example', r.invoke);
    await webIpcFor(r.invoke).search('대장균', { language: 'ko' });
    await webIpcFor(r.invoke).fetchPage('https://example.org/a?b=1');
    await skins.listSkins(r.invoke);
    await skins.readSkin('flasko-blue', r.invoke);
    await skins.installSkin('ab'.repeat(16), false, r.invoke);
    await skins.removeSkin('flasko-blue', r.invoke);
    await skins.pickSkinFile(r.invoke);
    await skins.discardStagedSkin('ab'.repeat(16), r.invoke);
    await skins.exportSkin('flasko', r.invoke);
    // 내 스킨 만들기(assistant Task 18): 토큰과 숫자만 담은 초안, 보관 id. 바이트·경로는 보내지 않는다.
    await skinDraft.pickSheet(r.invoke);
    await skinDraft.buildSkin(
      {
        name: 'Pal',
        author: 'Kim',
        licence: 'MIT',
        frame: { width: 32, height: 32 },
        states: {
          idle: { sheetToken: 'a', frames: 4, fps: 4 },
          talk: { sheetToken: 'a', frames: 4, fps: 4 },
          think: { sheetToken: 'a', frames: 4, fps: 4 },
          done: { sheetToken: 'a', frames: 4, fps: 4 },
        },
      },
      r.invoke,
    );
    await skinDraft.exportStagedSkin('ab'.repeat(16), r.invoke);
    await gallery.fetchGalleryIndex(r.invoke);
    await gallery.fetchGallerySkin('flasko-blue', r.invoke);
    await gallery.openSubmitPage('flasko-blue', r.invoke);
    // feat/github-upload: GitHub 커맨드, 래퍼마다 한 번씩(토큰은 githubSetToken 만 보낸다)
    await gh.githubSignInStart(r.invoke);
    await gh.githubSignInWait({}, r.invoke);
    await gh.githubAccount(r.invoke);
    await gh.githubSignOut(r.invoke);
    await gh.githubSetToken('ghp_FAKE0000000000000000000000000000000000', r.invoke);
    await gh.githubAppSettingsGet(r.invoke);
    await gh.githubAppSettingsSet({ clientId: null }, r.invoke);
    await gh.githubOwners({}, r.invoke);
    await gh.githubNameCheck('me', 'exp', r.invoke);
    await gh.githubResolveRepo('me/exp', r.invoke);
    await gh.githubPlan({ folder: 'labnote/001_A', target: { kind: 'update' }, sampleIds: [], infoFindings: [] }, r.invoke);
    await gh.githubUpload({ planId: 'p', choices: {} }, r.invoke);
    await gh.githubRetry({ folder: 'labnote/001_A' }, r.invoke);
    await gh.githubFolderStatus('labnote/001_A', r.invoke);
    await gh.githubStatuses(r.invoke);
    await gh.githubDefaultOwnerGet(r.invoke);
    await gh.githubDefaultOwnerSet('lab', r.invoke);
    await gh.githubUnlink('labnote/001_A', r.invoke);

    const expected = Object.fromEntries(
      Object.entries(fixture)
        .filter(([k]) => !PENDING_TS_WRAPPERS.includes(k))
        .map(([k, v]) => [k, [...v].sort()]),
    );
    expect(Object.fromEntries(r.sent)).toEqual(expected);
    // 아직 래퍼가 없다고 적어 둔 커맨드를 실제로는 보냈다면 목록이 낡은 것이다.
    for (const cmd of PENDING_TS_WRAPPERS) expect(r.sent.has(cmd)).toBe(false);
  });

  it('래퍼 대기 목록은 픽스처에 있는 커맨드만 담는다', () => {
    for (const cmd of PENDING_TS_WRAPPERS) expect(Object.keys(fixture)).toContain(cmd);
  });

  it('writeScanImage 는 vault_write_image 와 같은 원시 본문과 퍼센트 인코딩 헤더로 정확한 이름을 보낸다', async () => {
    const r = recorder();
    const bytes = new Uint8Array([7, 8]);
    let body: unknown;
    const invoke = (async (cmd: string, args?: unknown, options?: { headers?: Record<string, string> }) => {
      body = args;
      return (r.invoke as (c: string, a?: unknown, o?: unknown) => Promise<unknown>)(cmd, args, options);
    }) as never;
    await writeScanImage('실험/images/scans', 'LN-7K3M9QX2_u1_p1_20261015_2.jpg', bytes, invoke);
    expect(body).toBe(bytes);
    expect(r.headers.get('scan_write_image')).toEqual({
      'x-lno-dir': '%EC%8B%A4%ED%97%98%2Fimages%2Fscans',
      'x-lno-name': 'LN-7K3M9QX2_u1_p1_20261015_2.jpg',
    });
  });

  it('writeVaultImage 는 바이트를 원시 본문으로, 폴더와 이름은 퍼센트 인코딩한 헤더로 보낸다', async () => {
    const r = recorder();
    await writeVaultImage('실험/images', '붙여 넣기.png', new Uint8Array([1, 2]), r.invoke);
    expect(r.headers.get('vault_write_image')).toEqual({
      'x-lno-dir': '%EC%8B%A4%ED%97%98%2Fimages',
      'x-lno-name': '%EB%B6%99%EC%97%AC%20%EB%84%A3%EA%B8%B0.png',
    });
  });

  it('writeVaultAttachment 는 writeVaultImage 와 같은 원시 본문과 퍼센트 인코딩 헤더로 보낸다', async () => {
    const r = recorder();
    await writeVaultAttachment('실험/resources', '결과 1.csv', new Uint8Array([1, 2]), r.invoke);
    expect(r.headers.get('vault_write_attachment')).toEqual({
      'x-lno-dir': '%EC%8B%A4%ED%97%98%2Fresources',
      'x-lno-name': '%EA%B2%B0%EA%B3%BC%201.csv',
    });
  });
});
