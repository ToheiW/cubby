import { spawn, type ChildProcessWithoutNullStreams } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import readline from 'node:readline';
import { screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it } from 'vitest';
import App from './App.svelte';
import { renderApp } from './test/testVaultHarness';

interface WalFixtureHandle {
  fieldnotesDbPath: string;
  photoVaultDir: string;
  close: () => Promise<void>;
}

const openWalHolders: Array<() => Promise<void>> = [];

afterEach(async () => {
  while (openWalHolders.length > 0) {
    const close = openWalHolders.pop()!;
    await close();
  }
});

function snapshotBytes(filePath: string): Uint8Array {
  return new Uint8Array(fs.readFileSync(filePath));
}

function bytesEqual(a: Uint8Array, b: Uint8Array): boolean {
  if (a.length !== b.length) {
    return false;
  }
  for (let i = 0; i < a.length; i += 1) {
    if (a[i] !== b[i]) {
      return false;
    }
  }
  return true;
}

/**
 * Creates real WAL-mode standalone `fieldnotes.db` and `PhotoVault/vault.db` fixtures
 * with uncheckpointed `-wal` pages held open by a live Python `sqlite3` process,
 * verifying true WAL-safe zero-mutation reads across the Rust stdio bridge.
 */
async function createWalLegacyFixtures(baseDir: string): Promise<WalFixtureHandle> {
  const fnDir = path.join(baseDir, 'Library', 'Application Support', 'FieldNotes');
  const pvDir = path.join(baseDir, 'Documents', 'PhotoVault');
  const pvPhotosDir = path.join(pvDir, 'assets', 'photos');
  const pvAvatarsDir = path.join(pvDir, 'assets', 'avatars');
  const pvEnrolDir = path.join(pvDir, 'assets', 'enrolments');
  const pvInboxDir = path.join(pvDir, 'inbox');

  for (const dir of [fnDir, pvPhotosDir, pvAvatarsDir, pvEnrolDir, pvInboxDir]) {
    fs.mkdirSync(dir, { recursive: true });
  }

  fs.writeFileSync(path.join(pvAvatarsDir, 'mia.jpg'), 'mia-avatar-bytes');
  fs.writeFileSync(path.join(pvEnrolDir, 'mia_enrol.jpg'), 'mia-enrol-bytes');
  fs.writeFileSync(path.join(pvInboxDir, 'inbox_drop.jpg'), 'inbox-drop-bytes');

  for (let i = 1; i <= 22; i += 1) {
    const payload = `photo-bytes-${String(i).padStart(2, '0')}`;
    fs.writeFileSync(path.join(pvPhotosDir, `img_${String(i).padStart(2, '0')}.jpg`), payload);
  }

  const fieldnotesDbPath = path.join(fnDir, 'fieldnotes.db');
  const photoVaultDbPath = path.join(pvDir, 'vault.db');

  const pythonScript = `
import hashlib, sqlite3, sys

fn_path = sys.argv[1]
pv_path = sys.argv[2]

fn_conn = sqlite3.connect(fn_path)
fn_conn.execute("PRAGMA journal_mode = WAL")
fn_conn.execute("PRAGMA wal_autocheckpoint = 0")
fn_conn.executescript("""
CREATE TABLE app_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE classes (id INTEGER PRIMARY KEY, name TEXT NOT NULL, academic_year TEXT, archived INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
CREATE TABLE students (id INTEGER PRIMARY KEY, class_id INTEGER NOT NULL, full_name TEXT NOT NULL, short_name TEXT NOT NULL, nickname TEXT, pronouns TEXT, avatar_color TEXT NOT NULL DEFAULT 'blue', active INTEGER NOT NULL DEFAULT 1, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
CREATE TABLE domain_tags (id INTEGER PRIMARY KEY, name TEXT NOT NULL, color_token TEXT NOT NULL DEFAULT 'slate', created_at TEXT NOT NULL);
CREATE TABLE observations (id INTEGER PRIMARY KEY, class_id INTEGER NOT NULL, raw_text TEXT NOT NULL, is_quote INTEGER NOT NULL DEFAULT 0, is_milestone INTEGER NOT NULL DEFAULT 0, starred INTEGER NOT NULL DEFAULT 0, context_text TEXT, observed_at TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
CREATE TABLE observation_students (observation_id INTEGER NOT NULL, student_id INTEGER NOT NULL, PRIMARY KEY (observation_id, student_id));
CREATE TABLE observation_domains (observation_id INTEGER NOT NULL, domain_id INTEGER NOT NULL, PRIMARY KEY (observation_id, domain_id));
CREATE TABLE inbox_items (id INTEGER PRIMARY KEY, class_id INTEGER NOT NULL, raw_text TEXT NOT NULL, source TEXT NOT NULL DEFAULT 'quick_capture', captured_at TEXT NOT NULL, resolved_at TEXT);
""")
fn_conn.execute("PRAGMA wal_checkpoint(TRUNCATE)")
fn_conn.executescript("""
INSERT INTO app_settings (key, value) VALUES ('coverage_radar_target', '4'), ('active_class_id', '1');
INSERT INTO classes (id, name, academic_year, archived, created_at, updated_at) VALUES (1, 'K2 Bears', '2026-27', 0, '2026-08-20T08:00:00Z', '2026-08-20T08:00:00Z');
INSERT INTO students (id, class_id, full_name, short_name, nickname, pronouns, avatar_color, active, created_at, updated_at) VALUES
  (1, 1, 'Mia Chen', 'Mia', 'Mimi', 'she/her', 'rose', 1, '2026-08-20T08:05:00Z', '2026-08-20T08:05:00Z'),
  (2, 1, 'Leo Park', 'Leo', NULL, 'he/him', 'sky', 1, '2026-08-20T08:06:00Z', '2026-08-20T08:06:00Z');
INSERT INTO domain_tags (id, name, color_token, created_at) VALUES (1, 'Social', 'blue', '2026-08-20T08:00:00Z');
INSERT INTO observations (id, class_id, raw_text, is_quote, is_milestone, starred, context_text, observed_at, created_at, updated_at) VALUES
  (1, 1, 'Mia shared blocks with Leo.', 0, 1, 1, 'Morning play', '2026-09-02T09:15:00Z', '2026-09-02T09:15:00Z', '2026-09-02T09:15:00Z');
INSERT INTO observation_students (observation_id, student_id) VALUES (1, 1), (1, 2);
INSERT INTO observation_domains (observation_id, domain_id) VALUES (1, 1);
INSERT INTO inbox_items (id, class_id, raw_text, source, captured_at, resolved_at) VALUES
  (1, 1, 'Unresolved field note', 'quick_capture', '2026-09-03T10:00:00Z', NULL);
""")
fn_conn.commit()

pv_conn = sqlite3.connect(pv_path)
pv_conn.execute("PRAGMA journal_mode = WAL")
pv_conn.execute("PRAGMA wal_autocheckpoint = 0")
pv_conn.executescript("""
CREATE TABLE semesters (id INTEGER PRIMARY KEY, name TEXT NOT NULL, start_date TEXT, end_date TEXT, archived INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
CREATE TABLE categories (id INTEGER PRIMARY KEY, name TEXT NOT NULL);
CREATE TABLE students (id INTEGER PRIMARY KEY, name TEXT NOT NULL, picture_path TEXT, face_consent INTEGER NOT NULL DEFAULT 0, active INTEGER NOT NULL DEFAULT 1, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
CREATE TABLE activities (id INTEGER PRIMARY KEY, semester_id INTEGER NOT NULL, name TEXT NOT NULL, description TEXT, date TEXT NOT NULL, category_id INTEGER, picture_path TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
CREATE TABLE roster (activity_id INTEGER NOT NULL, student_id INTEGER NOT NULL, photo_count INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (activity_id, student_id));
CREATE TABLE photos (id INTEGER PRIMARY KEY, activity_id INTEGER, file_path TEXT NOT NULL, original_filename TEXT NOT NULL, content_hash TEXT, captured_at TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
CREATE TABLE faces (id INTEGER PRIMARY KEY, photo_id INTEGER, student_id INTEGER, source_path TEXT, box_x REAL NOT NULL, box_y REAL NOT NULL, box_w REAL NOT NULL, box_h REAL NOT NULL, embedding BLOB, dismissed INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL);
CREATE TABLE photo_tags (photo_id INTEGER NOT NULL, student_id INTEGER NOT NULL, source TEXT NOT NULL DEFAULT 'manual', face_id INTEGER, created_at TEXT NOT NULL, updated_at TEXT NOT NULL, PRIMARY KEY (photo_id, student_id));
CREATE TABLE face_references (id INTEGER PRIMARY KEY, student_id INTEGER NOT NULL, face_id INTEGER NOT NULL, added_at TEXT NOT NULL);
CREATE TABLE face_rejections (id INTEGER PRIMARY KEY, face_id INTEGER NOT NULL, student_id INTEGER NOT NULL, created_at TEXT NOT NULL);
CREATE TABLE report_selections (student_id INTEGER NOT NULL, photo_id INTEGER NOT NULL, created_at TEXT NOT NULL, PRIMARY KEY (student_id, photo_id));
CREATE TABLE report_done (student_id INTEGER NOT NULL, semester_id INTEGER NOT NULL, signed_off_at TEXT NOT NULL, PRIMARY KEY (student_id, semester_id));
CREATE TABLE report_notices (id INTEGER PRIMARY KEY, message TEXT NOT NULL, created_at TEXT NOT NULL);
""")
pv_conn.execute("PRAGMA wal_checkpoint(TRUNCATE)")
pv_conn.executescript("""
INSERT INTO semesters (id, name, start_date, end_date, archived, created_at, updated_at) VALUES
  (1, 'Fall 2026', '2026-08-20', '2026-12-18', 0, '2026-08-20T08:00:00Z', '2026-08-20T08:00:00Z');
INSERT INTO categories (id, name) VALUES (1, 'English');
INSERT INTO students (id, name, picture_path, face_consent, active, created_at, updated_at) VALUES
  (1, 'Mia', 'assets/avatars/mia.jpg', 1, 1, '2026-08-20T08:00:00Z', '2026-08-20T08:00:00Z'),
  (2, 'Leo P', NULL, 0, 1, '2026-08-20T08:00:00Z', '2026-08-20T08:00:00Z');
INSERT INTO activities (id, semester_id, name, description, date, category_id, picture_path, created_at, updated_at) VALUES
  (1, 1, 'Story Circle', 'Reading aloud', '2026-09-10', 1, NULL, '2026-09-10T09:00:00Z', '2026-09-10T09:00:00Z');
INSERT INTO roster (activity_id, student_id, photo_count) VALUES (1, 1, 3), (1, 2, 1);
""")

for idx in range(1, 23):
    fname = f"img_{idx:02d}.jpg"
    payload = f"photo-bytes-{idx:02d}".encode("utf-8")
    sha = hashlib.sha256(payload).hexdigest()
    pv_conn.execute(
        "INSERT INTO photos (id, activity_id, file_path, original_filename, content_hash, captured_at, created_at, updated_at) VALUES (?, 1, ?, ?, ?, '2026-09-10T09:10:00Z', '2026-09-10T09:10:00Z', '2026-09-10T09:10:00Z')",
        (idx, f"assets/photos/{fname}", fname, sha),
    )

onnx_blob = b"RAW_ONNX_128D_SECRET" * 8
pv_conn.execute(
    "INSERT INTO faces (id, photo_id, student_id, source_path, box_x, box_y, box_w, box_h, embedding, dismissed, created_at) VALUES (100, NULL, 1, 'assets/enrolments/mia_enrol.jpg', 0.1, 0.1, 0.4, 0.4, ?, 0, '2026-09-01T08:00:00Z')",
    (onnx_blob,),
)
pv_conn.execute(
    "INSERT INTO face_references (id, student_id, face_id, added_at) VALUES (100, 1, 100, '2026-09-01T08:00:00Z')"
)
for i in range(1, 22):
    face_id = 200 + i
    pv_conn.execute(
        "INSERT INTO faces (id, photo_id, student_id, source_path, box_x, box_y, box_w, box_h, embedding, dismissed, created_at) VALUES (?, ?, NULL, NULL, 0.2, 0.2, 0.3, 0.3, ?, 0, ?)",
        (face_id, i, onnx_blob, f"2026-09-10T09:{i:02d}:00Z"),
    )
    pv_conn.execute(
        "INSERT INTO face_references (id, student_id, face_id, added_at) VALUES (?, 1, ?, ?)",
        (face_id, face_id, f"2026-09-10T09:{i:02d}:00Z"),
    )

pv_conn.execute(
    "INSERT INTO photo_tags (photo_id, student_id, source, face_id, created_at, updated_at) VALUES (1, 1, 'face chip', 201, '2026-09-10T09:15:00Z', '2026-09-10T09:15:00Z')"
)
pv_conn.commit()

print("READY", flush=True)
sys.stdin.readline()
fn_conn.close()
pv_conn.close()
`;

  const proc: ChildProcessWithoutNullStreams = spawn(
    'python3',
    ['-c', pythonScript, fieldnotesDbPath, photoVaultDbPath],
    { stdio: ['pipe', 'pipe', 'pipe'] }
  );

  await new Promise<void>((resolve, reject) => {
    const rl = readline.createInterface({ input: proc.stdout });
    const stderr: string[] = [];
    proc.stderr.setEncoding('utf8');
    proc.stderr.on('data', (chunk: string) => stderr.push(chunk));
    rl.on('line', (line) => {
      if (line.trim() === 'READY') {
        rl.close();
        resolve();
      }
    });
    proc.once('exit', (code) => {
      rl.close();
      reject(new Error(`Python WAL fixture exited early (${code}): ${stderr.join('')}`));
    });
  });

  const close = async () => {
    if (proc.exitCode !== null || proc.killed) {
      return;
    }
    await new Promise<void>((resolve) => {
      proc.once('exit', () => resolve());
      proc.stdin.write('DONE\n');
      proc.stdin.end();
    });
  };
  openWalHolders.push(close);

  return {
    fieldnotesDbPath,
    photoVaultDir: pvDir,
    close,
  };
}

describe('Desktop Legacy Migration Wizard UI (real Rust WAL-safe importer)', () => {
  it('auto-detects default macOS paths from empty ClassroomSetupCard, previews Student Match Review & gallery cap, imports atomically without touching live files, and opens Classroom', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'LegacySetupCardVault' });

    const homeDir = path.join(ctx.paths.fixturesDir, 'mac-home');
    const fixtures = await createWalLegacyFixtures(homeDir);
    await ctx.bridge.setLegacyHomeOverride(homeDir);

    const fnWalPath = `${fixtures.fieldnotesDbPath}-wal`;
    const pvWalPath = `${path.join(fixtures.photoVaultDir, 'vault.db')}-wal`;
    expect(fs.statSync(fnWalPath).size).toBeGreaterThan(0);
    expect(fs.statSync(pvWalPath).size).toBeGreaterThan(0);
    const fnBeforeBytes = snapshotBytes(fixtures.fieldnotesDbPath);
    const fnWalBeforeBytes = snapshotBytes(fnWalPath);
    const pvBeforeBytes = snapshotBytes(path.join(fixtures.photoVaultDir, 'vault.db'));
    const pvWalBeforeBytes = snapshotBytes(pvWalPath);

    // Navigate to Classroom -> empty ClassroomSetupCard has subtle legacy import action
    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /classroom/i }));

    const setupCard = await screen.findByTestId('classroom-setup-card');
    await user.click(within(setupCard).getByTestId('setup-card-legacy-import-button'));

    const wizard = await screen.findByTestId('legacy-import-modal');
    await waitFor(() => {
      expect(within(wizard).getByTestId('legacy-import-fieldnotes-autodetected')).toBeInTheDocument();
      expect(within(wizard).getByTestId('legacy-import-photovault-autodetected')).toBeInTheDocument();
    });
    expect(within(wizard).getByTestId('legacy-import-fieldnotes-path')).toHaveValue(
      fixtures.fieldnotesDbPath
    );
    expect(within(wizard).getByTestId('legacy-import-photovault-path')).toHaveValue(
      fixtures.photoVaultDir
    );

    // Step 1 -> Step 2 (Review & Match)
    await user.click(within(wizard).getByTestId('legacy-import-next-to-review'));
    const reviewStep = await within(wizard).findByTestId('legacy-import-step-review');

    // Gallery cap 21 -> 20 trim surfaced, consent ON by default, PhotoVault/inbox toggle present
    expect(within(reviewStep).getByTestId('legacy-import-gallery-trims')).toHaveTextContent(
      /Mia.*20/i
    );
    const consentCheckbox = within(reviewStep).getByTestId(
      'legacy-import-preserve-consent-checkbox'
    );
    expect(consentCheckbox).toBeChecked();

    const inboxCheckbox = within(reviewStep).getByTestId('legacy-import-inbox-checkbox');
    expect(inboxCheckbox).not.toBeChecked();
    await user.click(inboxCheckbox);
    await waitFor(() => {
      expect(
        within(reviewStep).getByTestId('legacy-import-count-unassignedInboxPhotos')
      ).toHaveTextContent('1 new');
    });

    // Step 2 -> Step 3 (Commit)
    await user.click(within(wizard).getByTestId('legacy-import-commit-button'));
    await within(wizard).findByTestId('legacy-import-open-classroom-button');
    const resultStep = within(wizard).getByTestId('legacy-import-step-result');
    expect(resultStep).toHaveTextContent(/Import complete into K2 Bears/i);
    expect(within(resultStep).getByTestId('legacy-import-result-observations')).toHaveTextContent(
      '1 imported'
    );
    expect(within(resultStep).getByTestId('legacy-import-result-classroomPhotos')).toHaveTextContent(
      '22 imported'
    );

    // Live WAL source files remained byte-for-byte untouched
    expect(bytesEqual(snapshotBytes(fixtures.fieldnotesDbPath), fnBeforeBytes)).toBe(true);
    expect(bytesEqual(snapshotBytes(fnWalPath), fnWalBeforeBytes)).toBe(true);
    expect(bytesEqual(snapshotBytes(path.join(fixtures.photoVaultDir, 'vault.db')), pvBeforeBytes)).toBe(
      true
    );
    expect(bytesEqual(snapshotBytes(pvWalPath), pvWalBeforeBytes)).toBe(true);

    // Open Classroom -> lands straight in K2 Bears with imported observations & students
    await user.click(within(wizard).getByTestId('legacy-import-open-classroom-button'));
    await waitFor(() => {
      expect(screen.queryByTestId('legacy-import-modal')).not.toBeInTheDocument();
    });
    expect(await screen.findByText(/Mia shared blocks with Leo\./i)).toBeInTheDocument();

    // Verify raw ONNX secret never entered vault.db
    const vaultDbBytes = fs.readFileSync(path.join(ctx.vaultInfo!.path, 'vault.db'));
    expect(new TextDecoder('latin1').decode(vaultDbBytes).includes('RAW_ONNX_128D_SECRET')).toBe(
      false
    );
  });

  it('opens from Settings → Classroom using native pickers, supports manual Student Match Review pairing & consent-off demotion, and skips already-imported records on re-run via Manage Class', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'LegacySettingsAndRerunVault' });

    const externalDir = path.join(ctx.paths.fixturesDir, 'custom-legacy');
    const fixtures = await createWalLegacyFixtures(externalDir);

    // Open Settings -> Classroom tab -> Import Legacy Data…
    await user.click(await screen.findByTestId('sidebar-settings-button'));
    const settingsModal = await screen.findByTestId('settings-modal');
    await user.click(within(settingsModal).getByRole('tab', { name: /^classroom$/i }));
    await user.click(within(settingsModal).getByTestId('settings-open-legacy-import-button'));

    const wizard = await screen.findByTestId('legacy-import-modal');
    // Pick sources using native OS file & folder pickers
    ctx.shell.queueLegacyDatabaseFileResponse(fixtures.fieldnotesDbPath);
    await user.click(within(wizard).getByTestId('legacy-import-pick-fieldnotes'));
    ctx.shell.queueFolderResponse(fixtures.photoVaultDir);
    await user.click(within(wizard).getByTestId('legacy-import-pick-photovault'));

    // Choose Create a new Class ("K2 Owls")
    await user.click(within(wizard).getByRole('radio', { name: /create a new class/i }));
    await user.type(within(wizard).getByTestId('legacy-import-new-class-name'), 'K2 Owls');

    // Step 2: manually pair FieldNotes "Leo Park" with Photo Coverage "Leo P", then turn Face Consent OFF
    await user.click(within(wizard).getByTestId('legacy-import-next-to-review'));
    const table = await within(wizard).findByTestId('legacy-import-student-match-table');

    const leoSelect = within(table).getByLabelText(/Pair Photo Coverage student for Leo Park/i);
    await user.selectOptions(leoSelect, '2');
    await waitFor(() => {
      expect(within(table).getAllByRole('row')).toHaveLength(3); // header + Mia + merged Leo
    });

    const consentCheckbox = within(wizard).getByTestId('legacy-import-preserve-consent-checkbox');
    expect(consentCheckbox).toBeChecked();
    await user.click(consentCheckbox);
    await waitFor(() => {
      expect(within(wizard).queryByTestId('legacy-import-count-faceReferences')).toBeNull();
    });

    await user.click(within(wizard).getByTestId('legacy-import-commit-button'));
    await within(wizard).findByTestId('legacy-import-open-classroom-button');
    await user.click(within(wizard).getByTestId('legacy-import-open-classroom-button'));

    await waitFor(() => {
      expect(screen.queryByTestId('legacy-import-modal')).not.toBeInTheDocument();
      expect(screen.queryByTestId('settings-modal')).not.toBeInTheDocument();
    });

    // Verify Photo Activity tag was demoted to "was a face tag" when consent toggle was unchecked
    const header = await screen.findByTestId('classroom-header');
    await user.click(within(header).getByRole('tab', { name: /photo activities/i }));
    await user.click(await screen.findByText('Story Circle'));
    const activityView = await screen.findByTestId('photo-activity-workspace');
    await user.click(within(activityView).getByRole('button', { name: /img_01\.jpg/i }));
    const lightbox = await screen.findByTestId('classroom-photo-lightbox');
    expect(lightbox).toHaveTextContent(/was a face tag/i);
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByTestId('classroom-photo-lightbox')).not.toBeInTheDocument();
    });

    // Open Manage Class ⋯ from Classroom -> Students and re-run against K2 Owls -> shows skipped counts
    await user.click(within(header).getByRole('tab', { name: /students/i }));
    await user.click(await screen.findByTestId('manage-class-button'));
    const manageModal = await screen.findByTestId('manage-class-modal');
    await user.click(within(manageModal).getByTestId('manage-class-legacy-import-button'));

    const rerunWizard = await screen.findByTestId('legacy-import-modal');
    ctx.shell.queueLegacyDatabaseFileResponse(fixtures.fieldnotesDbPath);
    await user.click(within(rerunWizard).getByTestId('legacy-import-pick-fieldnotes'));
    ctx.shell.queueFolderResponse(fixtures.photoVaultDir);
    await user.click(within(rerunWizard).getByTestId('legacy-import-pick-photovault'));

    // Select Merge into existing Class (K2 Owls)
    await user.click(within(rerunWizard).getByRole('radio', { name: /merge into an existing class/i }));
    await user.click(within(rerunWizard).getByTestId('legacy-import-next-to-review'));

    const rerunTable = await within(rerunWizard).findByTestId('legacy-import-student-match-table');
    await user.selectOptions(
      within(rerunTable).getByLabelText(/Pair Photo Coverage student for Leo Park/i),
      '2'
    );
    const rerunConsent = within(rerunWizard).getByTestId(
      'legacy-import-preserve-consent-checkbox'
    );
    if ((rerunConsent as HTMLInputElement).checked) {
      await user.click(rerunConsent);
    }

    await waitFor(() => {
      const rerunCounts = within(rerunWizard).getByTestId('legacy-import-preview-counts');
      expect(rerunCounts).toHaveTextContent('0 new');
      expect(rerunCounts).toHaveTextContent(/already imported \(skipped\)/i);
    });

    // Escape closes wizard without closing Manage Class beneath it
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByTestId('legacy-import-modal')).not.toBeInTheDocument();
    });
    expect(screen.getByTestId('manage-class-modal')).toBeInTheDocument();
  });

  it('supports Settings keyboard tab navigation, surfaces invalid source errors cleanly, and allows manual Cubby target remapping against an ExistingClass', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'LegacyRemapExistingVault' });

    const existingClass = await ctx.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Dolphins', academicYear: '2026-27', coverageRadarTarget: 3 },
    });
    const existingMia = await ctx.bridge.mutate({
      op: 'createStudent',
      input: {
        classId: existingClass.id,
        fullName: 'Mia Chen',
        shortName: 'Mia',
        aliases: [],
        pronouns: 'she/her',
        avatarColor: 'rose',
      },
    });

    const fixturesDir = path.join(ctx.paths.fixturesDir, 'remap-legacy');
    const fixtures = await createWalLegacyFixtures(fixturesDir);
    const badDbPath = await ctx.createFixtureFile('not-a-db.db', { content: 'bad sqlite bytes' });

    // Open Settings and navigate tabs via ArrowRight to Classroom
    await user.click(await screen.findByTestId('sidebar-settings-button'));
    const settingsModal = await screen.findByTestId('settings-modal');
    const printTab = within(settingsModal).getByRole('tab', { name: /print profiles/i });
    printTab.focus();
    await user.keyboard('{ArrowRight}{ArrowRight}{ArrowRight}');
    const classroomTab = within(settingsModal).getByRole('tab', { name: /^classroom$/i });
    expect(classroomTab).toHaveAttribute('aria-selected', 'true');

    await user.click(within(settingsModal).getByTestId('settings-open-legacy-import-button'));
    const wizard = await screen.findByTestId('legacy-import-modal');

    // Invalid FieldNotes DB surfaces error alert cleanly and stays on Step 1
    ctx.shell.queueLegacyDatabaseFileResponse(badDbPath);
    await user.click(within(wizard).getByTestId('legacy-import-pick-fieldnotes'));
    await user.click(within(wizard).getByTestId('legacy-import-next-to-review'));
    expect(await within(wizard).findByTestId('legacy-import-error')).toHaveTextContent(
      /not a valid sqlite database/i
    );

    // Fix path to real WAL FieldNotes DB and target ExistingClass ("K2 Dolphins")
    ctx.shell.queueLegacyDatabaseFileResponse(fixtures.fieldnotesDbPath);
    await user.click(within(wizard).getByTestId('legacy-import-pick-fieldnotes'));
    await user.click(within(wizard).getByRole('radio', { name: /merge into an existing class/i }));
    await user.click(within(wizard).getByTestId('legacy-import-next-to-review'));

    const table = await within(wizard).findByTestId('legacy-import-student-match-table');
    const miaRow = within(table).getByTestId(`student-match-row-${existingMia.id}`);
    expect(miaRow).toHaveTextContent(/match existing/i);

    // Manually override Mia Chen -> Create new Student, then back to explicit Existing Student
    const miaTargetSelect = within(miaRow).getByLabelText(/Cubby target for Mia Chen/i);
    await user.selectOptions(miaTargetSelect, '__create_new__');
    await waitFor(() => {
      const select = within(table).getByLabelText(/Cubby target for Mia Chen/i);
      expect(select).toBeEnabled();
      expect(select).toHaveValue('__create_new__');
      expect(within(table).queryByTestId(`student-match-row-${existingMia.id}`)).toBeNull();
    });

    await user.selectOptions(
      within(table).getByLabelText(/Cubby target for Mia Chen/i),
      `existing:${existingMia.id}`
    );
    await waitFor(() => {
      expect(
        within(table).getByTestId(`student-match-row-${existingMia.id}`)
      ).toHaveTextContent(/match existing/i);
    });
  });
});
