import http from 'http';
import fs from 'fs';
import path from 'path';
import { spawn, execSync } from 'child_process';
import { fileURLToPath } from 'url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, '..', '..');
const MANIFESTS_DIR = path.join(__dirname, 'manifests');
const STATE_DIR = path.join(__dirname, '.state');
const PROJECTS_ROOT = path.join(process.env.LOCALAPPDATA || '', 'axiom-forge', 'projects');

fs.mkdirSync(STATE_DIR, { recursive: true });

function parseArgs() {
  const args = process.argv.slice(2);
  const out = {
    manifestId: 'deeptech_axon_onto_hybrid',
    model: 'qwen2.5-coder:7b',
    skipBuild: false,
  };
  for (let i = 0; i < args.length; i++) {
    if (args[i] === '--manifest' && i + 1 < args.length) out.manifestId = args[++i];
    else if (args[i] === '--model' && i + 1 < args.length) out.model = args[++i];
    else if (args[i] === '--skip-build') out.skipBuild = true;
  }
  return out;
}

function listFilesRec(dir, rootDir = dir) {
  if (!fs.existsSync(dir)) return [];
  const out = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (['target', '__pycache__', '.pytest_cache', 'node_modules', '.next'].includes(entry.name)) {
      continue;
    }
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      out.push(...listFilesRec(full, rootDir));
    } else if (entry.isFile()) {
      out.push({
        relPath: path.relative(rootDir, full).replace(/\\/g, '/'),
        size: fs.statSync(full).size,
        fullPath: full,
      });
    }
  }
  return out.sort((a, b) => a.relPath.localeCompare(b.relPath));
}

function readJsonSafe(filePath) {
  try {
    if (!fs.existsSync(filePath)) return null;
    return JSON.parse(fs.readFileSync(filePath, 'utf8'));
  } catch {
    return null;
  }
}

async function startMockManifestServer() {
  const server = http.createServer((req, res) => {
    const cleanUrl = (req.url || '/').split('?')[0];
    if (cleanUrl.startsWith('/api/axiom/manifest/')) {
      const mId = decodeURIComponent(cleanUrl.slice('/api/axiom/manifest/'.length)).replace(/[^a-zA-Z0-9_-]/g, '');
      const mPath = path.join(MANIFESTS_DIR, `${mId}.json`);
      if (!fs.existsSync(mPath)) {
        res.writeHead(404, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({ success: false, error: `Manifest ${mId} not found` }));
        return;
      }
      const data = JSON.parse(fs.readFileSync(mPath, 'utf8'));
      res.writeHead(200, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify({ success: true, data }));
      return;
    }
    res.writeHead(404, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({ success: false, error: 'Not found' }));
  });

  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  const { port } = server.address();
  return { server, host: `http://127.0.0.1:${port}` };
}

function auditGeneratedProject(projDir) {
  const files = listFilesRec(projDir);
  const byGroup = { spec: [], runtime: [], lab: [], controlPlane: [], axiom: [], other: [] };
  const forbiddenCrud = [];

  for (const f of files) {
    const low = f.relPath.toLowerCase();
    if (low.startsWith('spec/')) byGroup.spec.push(f.relPath);
    else if (low.startsWith('runtime/') || low === 'cargo.toml') byGroup.runtime.push(f.relPath);
    else if (low.startsWith('lab/')) byGroup.lab.push(f.relPath);
    else if (low.startsWith('control-plane/')) byGroup.controlPlane.push(f.relPath);
    else if (low.startsWith('.axiom/')) byGroup.axiom.push(f.relPath);
    else byGroup.other.push(f.relPath);

    if (
      low.startsWith('prisma/') ||
      low === 'schema.prisma' ||
      low.startsWith('src/app/') ||
      low === 'package.json' ||
      low === 'main.js' ||
      low === 'next.config.js'
    ) {
      forbiddenCrud.push(f.relPath);
    }
  }

  // Real-logic vs placeholder audit across Rust & Python files
  const placeholderHits = [];
  const signalHits = {
    artAxioms: 0,
    blake3: 0,
    sqlparser: 0,
    cActOrMuFormula: 0,
    piiToken: 0,
    nnModuleForward: 0,
    rustUnitTests: 0,
  };

  for (const f of files) {
    const low = f.relPath.toLowerCase();
    if (!(low.endsWith('.rs') || low.endsWith('.py'))) continue;
    const raw = fs.readFileSync(f.fullPath, 'utf8');
    const rawLow = raw.toLowerCase();

    if (/todo!\(|unimplemented!\(|\/\/\s*simulate|#\s*todo\b|#\s*simulate\b|notimplementederror/i.test(raw)) {
      placeholderHits.push(f.relPath);
    }
    if (/def\s+\w+\([^)]*\)\s*(?:->[^:]+)?:\s*(?:pass|\.\.\.)\s*(?:#.*)?$/m.test(raw)) {
      placeholderHits.push(`${f.relPath} (empty def pass/...)`);
    }

    if (/\bART_0[1-7]\b/.test(raw)) signalHits.artAxioms++;
    if (rawLow.includes('blake3')) signalHits.blake3++;
    if (rawLow.includes('sqlparser')) signalHits.sqlparser++;
    if (/(?:c_act|w_asset).*(?:s_blast|r_irrev)|p_urgency/i.test(raw)) signalHits.cActOrMuFormula++;
    if (raw.includes('{{PII_') || rawLow.includes('token_sanitizer') || rawLow.includes('pii_')) signalHits.piiToken++;
    if (raw.includes('nn.Module') && raw.includes('def forward(')) signalHits.nnModuleForward++;
    if (low.endsWith('.rs') && raw.includes('#[test]')) signalHits.rustUnitTests++;
  }

  const contracts = readJsonSafe(path.join(projDir, '.axiom', 'algorithmic_contracts.json'));
  const verifyReport = readJsonSafe(path.join(projDir, '.axiom', 'deeptech_verify_report.json'));
  const featureLedger = readJsonSafe(path.join(projDir, '.axiom', 'feature_ledger.json'));
  const genState = readJsonSafe(path.join(projDir, '.axiom', 'generation_state.json'));

  return {
    totalFilesOnDisk: files.length,
    groups: {
      specCount: byGroup.spec.length,
      runtimeCount: byGroup.runtime.length,
      labCount: byGroup.lab.length,
      controlPlaneCount: byGroup.controlPlane.length,
      axiomCount: byGroup.axiom.length,
      otherCount: byGroup.other.length,
    },
    fileList: byGroup,
    forbiddenCrudLeakage: forbiddenCrud,
    placeholderHits,
    domainSignals: signalHits,
    contractsSummary: contracts
      ? {
          formulas: contracts.formulas?.length ?? 0,
          constants: Object.keys(contracts.constants || {}).length,
          dimensions: contracts.dimensions?.length ?? 0,
          invariants: contracts.invariants?.length ?? 0,
          fileContracts: contracts.fileContracts?.length ?? 0,
        }
      : null,
    verifyReport,
    featureLedgerSummary: featureLedger
      ? {
          totalFeatures: featureLedger.totalFeatures,
          mappedFeatures: featureLedger.mappedFeatures,
          implementedFeatures: featureLedger.implementedFeatures,
          coveragePct: featureLedger.coveragePct,
        }
      : null,
    warnings: genState?.warnings || [],
  };
}

async function main() {
  const opts = parseArgs();
  const suffix = Date.now().toString(36);
  const projectId = `e2e-${opts.manifestId}-${suffix}`;
  const projDir = path.join(PROJECTS_ROOT, projectId);

  if (!opts.skipBuild) {
    console.log('[DeepTech E2E] Compiling e2e_runner binary...');
    execSync('cargo build --manifest-path src-tauri/Cargo.toml --bin e2e_runner', {
      cwd: REPO_ROOT,
      stdio: 'inherit',
    });
  }

  const { server, host } = await startMockManifestServer();
  console.log(`[DeepTech E2E] Mock manifest server listening on ${host}`);
  console.log(`[DeepTech E2E] Launching e2e_runner: manifest=${opts.manifestId}, project=${projectId}, model=${opts.model}`);

  const runnerExe = path.join(
    REPO_ROOT,
    'src-tauri',
    'target',
    'debug',
    process.platform === 'win32' ? 'e2e_runner.exe' : 'e2e_runner'
  );

  const startedAt = Date.now();
  const metrics = [];
  let doneOk = false;
  let runnerErr = null;

  try {
    await new Promise((resolve) => {
      const child = spawn(
        runnerExe,
        [
          '--manifest-id',
          opts.manifestId,
          '--project-id',
          projectId,
          '--host',
          host,
          '--model',
          opts.model,
        ],
        {
          cwd: REPO_ROOT,
          env: { ...process.env, AXIOM_E2E_HEADLESS: '1' },
          stdio: ['ignore', 'pipe', 'pipe'],
        }
      );

      let stdoutBuf = '';
      child.stdout.on('data', (chunk) => {
        stdoutBuf += chunk.toString('utf8');
        const lines = stdoutBuf.split(/\r?\n/);
        stdoutBuf = lines.pop() ?? '';
        for (const line of lines) {
          if (line.startsWith('__AXIOM_LLM_METRIC__:')) {
            try {
              const m = JSON.parse(line.slice('__AXIOM_LLM_METRIC__:'.length));
              metrics.push(m);
            } catch {}
          } else if (line.startsWith('__AXIOM_PROGRESS__:')) {
            try {
              const p = JSON.parse(line.slice('__AXIOM_PROGRESS__:'.length));
              console.log(`[${p.phase}] (${p.progress}%) ${p.message}`);
            } catch {}
          } else if (line.startsWith('__AXIOM_E2E_DONE__:OK')) {
            doneOk = true;
          }
        }
      });

      child.stderr.on('data', (chunk) => {
        const txt = chunk.toString('utf8').trim();
        if (txt) {
          if (txt.includes('__AXIOM_E2E_ERROR__:')) runnerErr = txt;
          console.error(`[e2e_runner stderr] ${txt}`);
        }
      });

      child.on('close', (code) => {
        if (code !== 0 && !runnerErr) runnerErr = `Exit code ${code}`;
        resolve();
      });
    });
  } finally {
    server.close();
  }

  const durationSec = Number(((Date.now() - startedAt) / 1000).toFixed(1));
  const audit = auditGeneratedProject(projDir);

  const llmCalls = metrics.filter((m) => m.mode !== 'deterministic');
  const zoneCounts = llmCalls.reduce((acc, m) => {
    const z = m.zone || 'unknown';
    acc[z] = (acc[z] || 0) + 1;
    return acc;
  }, {});
  const peakPromptTokens = llmCalls.reduce((mx, m) => Math.max(mx, m.promptTokensEst || 0), 0);
  const totalTokens = llmCalls.reduce((sum, m) => sum + (m.totalTokens || 0), 0);

  const report = {
    generatedAt: new Date().toISOString(),
    manifestId: opts.manifestId,
    projectId,
    projDir,
    model: opts.model,
    doneOk,
    runnerErr,
    durationSec,
    telemetry: {
      totalMetricEvents: metrics.length,
      deterministicCount: metrics.filter((m) => m.mode === 'deterministic').length,
      llmCallCount: llmCalls.length,
      zoneCounts,
      peakPromptTokens,
      totalTokens,
    },
    audit,
    metrics,
  };

  const reportPath = path.join(STATE_DIR, 'deeptech-last-report.json');
  fs.writeFileSync(reportPath, JSON.stringify(report, null, 2));

  console.log('\n================ GOLDEN DEEPTECH E2E SCORECARD ================');
  console.log(`Project Dir : ${projDir}`);
  console.log(`Duration    : ${durationSec}s | doneOk=${doneOk} | err=${runnerErr ?? 'none'}`);
  console.log(`Files       : spec=${audit.groups.specCount}, runtime=${audit.groups.runtimeCount}, lab=${audit.groups.labCount}, ui=${audit.groups.controlPlaneCount}, forbiddenCrud=${audit.forbiddenCrudLeakage.length}`);
  console.log(`Contracts   : ${JSON.stringify(audit.contractsSummary)}`);
  console.log(`Telemetry   : llmCalls=${llmCalls.length}, det=${report.telemetry.deterministicCount}, zones=${JSON.stringify(zoneCounts)}, peakPromptTok=${peakPromptTokens}`);
  console.log(`Signals     : ${JSON.stringify(audit.domainSignals)}`);
  console.log(`Placeholders: ${JSON.stringify(audit.placeholderHits)}`);
  console.log(`VerifyReport: ${JSON.stringify(audit.verifyReport)}`);
  console.log(`Saved Report: ${reportPath}`);
  console.log('===============================================================\n');

  if (!doneOk) {
    process.exit(1);
  }
}

main().catch((err) => {
  console.error('[DeepTech E2E Fatal]', err);
  process.exit(1);
});
