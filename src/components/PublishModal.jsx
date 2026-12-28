import React, { useEffect, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import {
  X,
  Rocket,
  Github,
  Database,
  Globe,
  ShieldCheck,
  CheckCircle2,
  AlertCircle,
  Loader2,
  ExternalLink,
  Copy,
  Check,
  RefreshCw,
  Settings,
  Lock,
  Unlock,
  KeyRound,
  Cloud,
  Sparkles,
  ChevronDown,
  ChevronUp,
  Info,
  Server,
  Monitor,
  Package,
  Smartphone,
  QrCode,
  HelpCircle
} from 'lucide-react';
import { TOKEN_GUIDES } from '../lib/token-guides';

const MOBILE_MODES = [
  {
    id: 'expo_eas_preview',
    name: 'Preview APK + QR',
    cost: 'Free (30 builds/mo)',
    summary: 'Expo EAS Internal',
    info: {
      bestFor: 'Instant installable Android APK (or iOS Ad-Hoc build) with a scannable QR code for testing on real phones.',
      pros: [
        'No Android Studio or Xcode required locally',
        'Generates a QR code link for testers',
        'Configures eas.json & runtimeVersion automatically'
      ],
      tradeoff: 'Requires an Expo (EAS) access token and ~3–8 min cloud build queue.'
    }
  },
  {
    id: 'expo_eas_ota',
    name: 'OTA Instant Update',
    cost: 'Free (~30s)',
    summary: 'EAS Update',
    info: {
      bestFor: 'Pushing JS/UI bugfixes & copy changes straight to installed Preview or Production apps.',
      pros: [
        'Bypasses App Store & Google Play review delays',
        'Publishes in under 30 seconds',
        'Targets specific channel (preview / production)'
      ],
      tradeoff: 'Only updates JS/assets (native plugin/SDK changes require a new EAS build).'
    }
  },
  {
    id: 'expo_eas_store',
    name: 'Store Build (AAB / IPA)',
    cost: 'EAS Production',
    summary: 'Play Store & TestFlight',
    info: {
      bestFor: 'Generating signed production bundles ready for Google Play Console and Apple TestFlight.',
      pros: [
        'Auto-increments build numbers',
        'Generates Google Play .aab and iOS .ipa',
        'Optional --auto-submit flag'
      ],
      tradeoff: 'Store submission requires Google Play ($25 one-time) or Apple Developer ($99/yr) credentials.'
    }
  },
  {
    id: 'expo_github_ci',
    name: 'GitHub Actions CI',
    cost: 'Free (Public) / Min quota',
    summary: 'Automated Tag Builds',
    info: {
      bestFor: 'Teams automating mobile releases whenever a mobile-vX.Y.Z tag is pushed to GitHub.',
      pros: [
        'Zero local eas-cli needed',
        'Generates .github/workflows/release-mobile-eas.yml',
        'Reproducible CI release pipeline'
      ],
      tradeoff: 'Add EXPO_TOKEN once under GitHub Repo → Settings → Secrets → Actions.'
    }
  }
];

const MOBILE_PLATFORM_OPTIONS = [
  { id: 'android', label: 'Android', ext: 'APK / AAB' },
  { id: 'ios', label: 'iOS', ext: 'IPA / Ad-Hoc' },
  { id: 'all', label: 'Both', ext: 'Android + iOS' }
];

const MOBILE_EXTRA_INFO = {
  bundleId:
    'Unique reverse-DNS identifier for Google Play & Apple App Store (e.g. com.yourbrand.myapp). Cannot be changed after publishing to the stores.',
  storeCredentials:
    'Direct store auto-submit requires a Google Play Service Account JSON ($25 one-time Play Console account) or Apple App Store Connect API Key ($99/yr Apple Developer account). Run "npx eas credentials" once if not yet linked.'
};

const DESKTOP_MODES = [
  {
    id: 'desktop_github',
    name: 'Cloud Cross-Platform CI',
    cost: 'Free (Public) / Min quota',
    summary: 'GitHub Actions matrix',
    info: {
      bestFor: 'Building installers for Windows (.msi/.exe), macOS (.dmg), and Linux (.AppImage/.deb) from one PC.',
      pros: [
        'Zero local cross-compilation toolchains needed',
        'Automatically creates GitHub Release on tag push',
        'Optional auto-updater JSON manifest (latest.json / latest.yml)'
      ],
      tradeoff: 'Requires a GitHub token and takes ~5–12 minutes in GitHub Actions runners.'
    }
  },
  {
    id: 'desktop_local',
    name: 'Local Native Build',
    cost: '$0 / Offline',
    summary: 'Compile on this PC',
    info: {
      bestFor: 'Instant native packaging for your current OS without cloud CI minutes.',
      pros: [
        'Works 100% offline with zero tokens required',
        'Uses your local Rust / Node toolchain directly',
        'Optional 1-click upload of built installers to GitHub Releases'
      ],
      tradeoff: 'Only builds installers for the OS you are currently running.'
    }
  }
];

const DESKTOP_PLATFORM_OPTIONS = [
  { id: 'windows', label: 'Windows', ext: '.msi / .exe' },
  { id: 'macos', label: 'macOS', ext: '.dmg' },
  { id: 'linux', label: 'Linux', ext: '.AppImage / .deb' }
];

const DESKTOP_EXTRA_INFO = {
  autoUpdater:
    'Configures your app to check GitHub Releases for updates (Tauri v2 creates latest.json with createUpdaterArtifacts; Electron adds publish: github for latest.yml).',
  codeSigning:
    'Unsigned installers work immediately but may show Windows SmartScreen / macOS Gatekeeper warnings. To sign automatically in Cloud CI, add repository secrets: WINDOWS_CERTIFICATE, APPLE_CERTIFICATE, and TAURI_SIGNING_PRIVATE_KEY (+ password secrets).'
};

const DEPLOY_PROVIDERS = [
  {
    id: 'vercel',
    name: 'Vercel',
    cost: '$0–20/mo',
    summary: 'Serverless PaaS',
    info: {
      bestFor: 'Fastest zero-ops launch for Next.js web apps & marketing sites.',
      pros: ['Instant global CDN & preview URLs', 'Zero server maintenance', 'Native Blob & Edge middleware'],
      tradeoff: 'Serverless function timeouts & usage-based billing at higher traffic.'
    }
  },
  {
    id: 'hetzner',
    name: 'Hetzner Cloud',
    cost: '~€3.79/mo',
    summary: 'Docker + Caddy VPS',
    info: {
      bestFor: 'Best price/performance in EU for full-stack apps, AI routes, cron & Postgres.',
      pros: ['No serverless timeouts or cold starts', 'Free local Postgres 16 & Redis 7 containers', 'Auto HTTPS via Caddy + UFW firewall (22/80/443)'],
      tradeoff: 'Single dedicated VM — you own OS updates & backups (redeploy via /opt/axon/redeploy.sh).'
    }
  },
  {
    id: 'digitalocean',
    name: 'DigitalOcean',
    cost: '~$4–6/mo',
    summary: 'Ubuntu Droplet',
    info: {
      bestFor: 'Simple global VPS alternative with the same Docker + Caddy stack.',
      pros: ['Predictable monthly pricing', 'Identical Docker + auto-HTTPS + Postgres setup', 'Global regions (FRA, AMS, NYC, LON)'],
      tradeoff: 'Slightly higher cost per vCPU/RAM than Hetzner Cloud.'
    }
  },
  {
    id: 'coolify',
    name: 'Coolify',
    cost: '€0 (self-host)',
    summary: 'Your own PaaS API',
    info: {
      bestFor: 'Agencies & builders hosting 5–20+ apps on one existing Hetzner/VPS server.',
      pros: ['No extra server cost per new app', 'Automatic Git push deploys & ENV management', 'Built-in SSL, logs, and container management'],
      tradeoff: 'Requires an already running Coolify v4 instance and API token.'
    }
  },
  {
    id: 'aws_lightsail',
    name: 'AWS Lightsail',
    cost: '~$5/mo',
    summary: 'Pure-Rust SigV4 VPS',
    info: {
      bestFor: 'Teams already on AWS who want predictable flat-rate pricing with full root control.',
      pros: ['Signed locally via pure-Rust AWS SigV4 (no AWS CLI needed)', 'Opens ports 80/443 automatically for Caddy HTTPS', 'Docker + Postgres 16 + Redis 7 cloud-init'],
      tradeoff: 'Requires IAM Access Key ID & Secret Key with Lightsail permissions.'
    }
  },
  {
    id: 'vultr',
    name: 'Vultr Cloud',
    cost: '~$5/mo',
    summary: 'Global Cloud VPS',
    info: {
      bestFor: 'Fast global Ubuntu 24.04 VPS deployment with 32+ worldwide data centers.',
      pros: ['Simple REST API v2 provisioning', 'Docker + Caddy auto-HTTPS + UFW firewall', 'Free local Postgres 16 container option'],
      tradeoff: 'Requires a Vultr API token (whitelist your IP if enforced in Vultr settings).'
    }
  },
  {
    id: 'fly',
    name: 'Fly.io',
    cost: '$0–5/mo',
    summary: 'Edge Containers',
    info: {
      bestFor: 'Auto-sleeping containers close to global users with built-in TLS and zero VM maintenance.',
      pros: ['Generates fly.toml & provisions app via Machines API', 'Scale-to-zero saves costs for low-traffic apps', 'Built-in HTTPS on *.fly.dev'],
      tradeoff: 'Requires flyctl CLI installed locally for remote container builds.'
    }
  }
];

const AWS_REGIONS = [
  { id: 'eu-central-1', label: 'Frankfurt (EU) — eu-central-1' },
  { id: 'eu-west-1', label: 'Ireland (EU) — eu-west-1' },
  { id: 'us-east-1', label: 'Virginia (US East) — us-east-1' },
  { id: 'us-west-2', label: 'Oregon (US West) — us-west-2' }
];
const AWS_BUNDLES = [
  { id: 'nano_3_0', label: 'Nano — 0.5 GB RAM / 2 vCPU (~$3.50/mo)' },
  { id: 'micro_3_0', label: 'Micro — 1 GB RAM / 2 vCPU (~$5/mo)' },
  { id: 'small_3_0', label: 'Small — 2 GB RAM / 2 vCPU (~$12/mo)' }
];
const VULTR_REGIONS = [
  { id: 'fra', label: 'Frankfurt (EU) — fra' },
  { id: 'ams', label: 'Amsterdam (EU) — ams' },
  { id: 'lhr', label: 'London (EU) — lhr' },
  { id: 'ewr', label: 'New Jersey (US) — ewr' },
  { id: 'sjc', label: 'Silicon Valley (US) — sjc' }
];
const VULTR_PLANS = [
  { id: 'vc2-1c-1gb', label: 'Regular — 1 vCPU / 1 GB (~$5/mo)' },
  { id: 'vc2-1c-2gb', label: 'Regular — 1 vCPU / 2 GB (~$10/mo)' },
  { id: 'vc2-2c-4gb', label: 'Regular — 2 vCPU / 4 GB (~$20/mo)' }
];
const FLY_REGIONS = [
  { id: 'fra', label: 'Frankfurt (EU) — fra' },
  { id: 'ams', label: 'Amsterdam (EU) — ams' },
  { id: 'lhr', label: 'London (EU) — lhr' },
  { id: 'iad', label: 'Ashburn (US East) — iad' },
  { id: 'sjc', label: 'San Jose (US West) — sjc' }
];

const HETZNER_REGIONS = [
  { id: 'fsn1', label: 'Falkenstein (EU) — fsn1' },
  { id: 'nbg1', label: 'Nuremberg (EU) — nbg1' },
  { id: 'hel1', label: 'Helsinki (EU) — hel1' },
  { id: 'ash', label: 'Ashburn (US East) — ash' }
];
const HETZNER_SIZES = [
  { id: 'cx22', label: 'CX22 — 2 vCPU / 4 GB (~€3.79/mo)' },
  { id: 'cx32', label: 'CX32 — 4 vCPU / 8 GB (~€6.80/mo)' },
  { id: 'cpx11', label: 'CPX11 — 2 AMD / 2 GB (~€3.85/mo)' }
];
const DO_REGIONS = [
  { id: 'fra1', label: 'Frankfurt (EU) — fra1' },
  { id: 'ams3', label: 'Amsterdam (EU) — ams3' },
  { id: 'lon1', label: 'London (EU) — lon1' },
  { id: 'nyc3', label: 'New York (US) — nyc3' }
];
const DO_SIZES = [
  { id: 's-1vcpu-1gb', label: 'Basic — 1 vCPU / 1 GB (~$6/mo)' },
  { id: 's-1vcpu-2gb', label: 'Basic — 1 vCPU / 2 GB (~$12/mo)' },
  { id: 's-2vcpu-2gb', label: 'Basic — 2 vCPU / 2 GB (~$18/mo)' }
];

const DB_MODE_INFO = {
  local_docker: 'Runs PostgreSQL 16 inside a private Docker volume on your VPS (€0 extra, port 5432 closed externally).',
  neon: 'Serverless PostgreSQL with automatic pooling (DATABASE_URL) & direct migrations (DIRECT_URL).',
  custom_url: 'Connect any existing managed PostgreSQL instance (RDS, Supabase, Railway, or self-hosted).',
  skip: 'Skip automatic database provisioning and configure DATABASE_URL manually later.'
};

const NEON_REGIONS = [
  { id: 'aws-eu-central-1', label: 'Europe (Frankfurt) — aws-eu-central-1' },
  { id: 'aws-us-east-2', label: 'US East (Ohio) — aws-us-east-2' },
  { id: 'aws-us-west-2', label: 'US West (Oregon) — aws-us-west-2' },
  { id: 'aws-ap-southeast-1', label: 'Asia Pacific (Singapore) — aws-ap-southeast-1' }
];

const PIPELINE_STEPS = [
  { key: 'prepare', label: 'Prepare' },
  { key: 'github', label: 'GitHub' },
  { key: 'database', label: 'Neon DB' },
  { key: 'prisma', label: 'Prisma' },
  { key: 'vercel', label: 'Vercel' },
  { key: 'deploy', label: 'Build' },
  { key: 'domain', label: 'Domain' }
];

function TokenChip({ label, ok, required = false }) {
  return (
    <span
      className={`inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full text-xs font-medium border ${
        ok
          ? 'bg-emerald-500/10 border-emerald-500/30 text-emerald-300'
          : required
          ? 'bg-rose-500/10 border-rose-500/30 text-rose-300'
          : 'bg-slate-800/80 border-slate-700 text-slate-400'
      }`}
    >
      {ok ? (
        <CheckCircle2 className="w-3.5 h-3.5 text-emerald-400" />
      ) : (
        <AlertCircle className={`w-3.5 h-3.5 ${required ? 'text-rose-400' : 'text-slate-500'}`} />
      )}
      {label}
      {!ok && required && <span className="opacity-75">(Required)</span>}
    </span>
  );
}

export default function PublishModal({ isOpen, onClose, project, onPublished }) {
  const navigate = useNavigate();

  const [preflight, setPreflight] = useState(null);
  const [loadingPreflight, setLoadingPreflight] = useState(false);
  const [preflightError, setPreflightError] = useState(null);

  // Form state
  const [deployProvider, setDeployProvider] = useState('vercel'); // 'vercel' | 'hetzner' | 'digitalocean' | 'coolify'
  const [openProviderInfo, setOpenProviderInfo] = useState(null);
  const [openDbInfo, setOpenDbInfo] = useState(null);
  const [vpsRegion, setVpsRegion] = useState('fsn1');
  const [vpsSize, setVpsSize] = useState('cx22');
  const [includeLocalRedis, setIncludeLocalRedis] = useState(false);
  const [coolifyUrl, setCoolifyUrl] = useState('');
  const [coolifyProjectUuid, setCoolifyProjectUuid] = useState('');
  const [coolifyServerUuid, setCoolifyServerUuid] = useState('');
  // Desktop release state (Tauri v2 / Electron)
  const [releaseVersion, setReleaseVersion] = useState('0.1.0');
  const [desktopPlatforms, setDesktopPlatforms] = useState(['windows', 'macos', 'linux']);
  const [enableAutoUpdater, setEnableAutoUpdater] = useState(true);
  const [uploadLocalToGithub, setUploadLocalToGithub] = useState(false);
  const [openDesktopInfo, setOpenDesktopInfo] = useState(null);
  // Mobile release state (Expo EAS)
  const [mobilePlatform, setMobilePlatform] = useState('android');
  const [mobileBundleId, setMobileBundleId] = useState('');
  const [mobileOtaChannel, setMobileOtaChannel] = useState('preview');
  const [mobileOtaMessage, setMobileOtaMessage] = useState('UI & feature update');
  const [mobileAutoSubmit, setMobileAutoSubmit] = useState(false);
  const [openMobileInfo, setOpenMobileInfo] = useState(null);
  const [repoName, setRepoName] = useState('');
  const [isPrivateRepo, setIsPrivateRepo] = useState(false);
  const [dbMode, setDbMode] = useState('neon'); // 'neon' | 'custom_url' | 'skip'
  const [openTokenGuide, setOpenTokenGuide] = useState(null);
  const [neonRegion, setNeonRegion] = useState('aws-eu-central-1');
  const [customDatabaseUrl, setCustomDatabaseUrl] = useState('');
  const [runPrismaPush, setRunPrismaPush] = useState(true);
  const [allowDestructivePush, setAllowDestructivePush] = useState(false);
  const [bootstrapAdminEmail, setBootstrapAdminEmail] = useState('');
  const [bootstrapAdminPassword, setBootstrapAdminPassword] = useState('');
  const [showAdminBootstrap, setShowAdminBootstrap] = useState(false);
  const [syncLocalEnvKeys, setSyncLocalEnvKeys] = useState(true);
  const [customDomain, setCustomDomain] = useState('');
  const [attachWildcardSubdomain, setAttachWildcardSubdomain] = useState(false);
  const [autoCloudflareDns, setAutoCloudflareDns] = useState(false);
  const [vercelTeamId, setVercelTeamId] = useState('');
  const [showAdvanced, setShowAdvanced] = useState(false);
  const [showCacheEnv, setShowCacheEnv] = useState(false);
  const [upstashUrl, setUpstashUrl] = useState('');
  const [upstashToken, setUpstashToken] = useState('');
  const [redisUrl, setRedisUrl] = useState('');
  const [blobReadWriteToken, setBlobReadWriteToken] = useState('');
  const [showAuthSetup, setShowAuthSetup] = useState(false);
  const [googleClientId, setGoogleClientId] = useState('');
  const [googleClientSecret, setGoogleClientSecret] = useState('');
  const [githubClientId, setGithubClientId] = useState('');
  const [githubClientSecret, setGithubClientSecret] = useState('');

  // Execution state
  const [isPublishing, setIsPublishing] = useState(false);
  const [progress, setProgress] = useState({ step: 'prepare', percent: 0, message: '' });
  const [publishResult, setPublishResult] = useState(null);
  const [publishError, setPublishError] = useState(null);

  // Domain verification state
  const [isVerifyingDomain, setIsVerifyingDomain] = useState(false);
  const [domainVerifyInfo, setDomainVerifyInfo] = useState(null);
  const [copiedKey, setCopiedKey] = useState(null);

  useEffect(() => {
    if (!isOpen || !project?.id) return;

    let cancelled = false;
    setLoadingPreflight(true);
    setPreflightError(null);
    setPublishError(null);
    setPublishResult(null);
    setDomainVerifyInfo(null);
    setAllowDestructivePush(false);
    setAttachWildcardSubdomain(false);
    setBootstrapAdminPassword('');
    setGoogleClientSecret('');
    setGithubClientSecret('');

    window.electronAPI.publish
      .getPreflight(project.id)
      .then((data) => {
        if (cancelled) return;
        setPreflight(data);
        setRepoName(data.suggestedRepoName || '');
        const detectedDesktop = data.projectKind === 'tauri' || data.projectKind === 'electron';
        const detectedMobile = !detectedDesktop && (data.projectKind === 'expo' || Boolean(data.isExpo));
        if (detectedDesktop) {
          setDeployProvider(
            data.existingState?.deployProvider === 'desktop_local' ? 'desktop_local' : 'desktop_github'
          );
          setReleaseVersion(data.desktopVersion || '0.1.0');
        } else if (detectedMobile) {
          const saved = data.existingState?.deployProvider;
          setDeployProvider(
            saved === 'expo_eas_ota' || saved === 'expo_eas_store' || saved === 'expo_github_ci'
              ? saved
              : 'expo_eas_preview'
          );
          setReleaseVersion(data.mobileVersion || '0.1.0');
          setMobileBundleId(data.existingState?.mobileBundleId || data.mobileBundleId || '');
        } else if (data.existingState?.deployProvider) {
          setDeployProvider(data.existingState.deployProvider);
        }
        if (data.coolifyUrlSaved) {
          setCoolifyUrl(data.coolifyUrlSaved);
        } else if (data.existingState?.coolifyBaseUrl) {
          setCoolifyUrl(data.existingState.coolifyBaseUrl);
        }
        if (!data.hasPrisma) {
          setDbMode('skip');
        } else if (data.existingState?.deployProvider === 'hetzner' || data.existingState?.deployProvider === 'digitalocean') {
          setDbMode('local_docker');
        } else if (data.hasNeonToken) {
          setDbMode('neon');
        } else {
          setDbMode('custom_url');
        }
        if (data.existingState?.customDomain) {
          setCustomDomain(data.existingState.customDomain);
        } else {
          setCustomDomain('');
        }
        setAutoCloudflareDns(Boolean(data.hasCloudflareToken && data.existingState?.customDomain));
      })
      .catch((err) => {
        if (cancelled) return;
        setPreflightError(typeof err === 'string' ? err : err?.message || 'Preflight check failed');
      })
      .finally(() => {
        if (!cancelled) setLoadingPreflight(false);
      });

    return () => {
      cancelled = true;
    };
  }, [isOpen, project?.id]);

  useEffect(() => {
    if (!isOpen || !project?.id) return;
    const unsubscribe = window.electronAPI.publish.onProgress((payload) => {
      if (payload?.projectId === project.id) {
        setProgress({
          step: payload.step || 'prepare',
          percent: typeof payload.percent === 'number' ? payload.percent : 0,
          message: payload.message || ''
        });
      }
    });
    return () => {
      if (typeof unsubscribe === 'function') unsubscribe();
    };
  }, [isOpen, project?.id]);

  if (!isOpen || !project) return null;

  const isDesktop = preflight?.projectKind === 'tauri' || preflight?.projectKind === 'electron';
  const isMobile = !isDesktop && (preflight?.projectKind === 'expo' || Boolean(preflight?.isExpo));
  const isMobileGithubCi = isMobile && deployProvider === 'expo_github_ci';
  const isMobileOta = isMobile && deployProvider === 'expo_eas_ota';
  const isMobileStore = isMobile && deployProvider === 'expo_eas_store';
  const isDesktopCloud = isDesktop && deployProvider !== 'desktop_local';
  const isDesktopLocal = isDesktop && deployProvider === 'desktop_local';
  const isVpsProvider =
    !isDesktop &&
    !isMobile &&
    (deployProvider === 'hetzner' ||
      deployProvider === 'digitalocean' ||
      deployProvider === 'coolify' ||
      deployProvider === 'aws_lightsail' ||
      deployProvider === 'vultr' ||
      deployProvider === 'fly');
  const isVmVps =
    deployProvider === 'hetzner' ||
    deployProvider === 'digitalocean' ||
    deployProvider === 'aws_lightsail' ||
    deployProvider === 'vultr';
  const missingProviderToken =
    !isDesktop &&
    !isMobile &&
    preflight &&
    ((deployProvider === 'vercel' && !preflight.hasVercelToken) ||
      (deployProvider === 'hetzner' && !preflight.hasHetznerToken) ||
      (deployProvider === 'digitalocean' && !preflight.hasDigitaloceanToken) ||
      (deployProvider === 'aws_lightsail' && !preflight.hasAwsCredentials) ||
      (deployProvider === 'vultr' && !preflight.hasVultrToken) ||
      (deployProvider === 'fly' && !preflight.hasFlyToken) ||
      (deployProvider === 'coolify' && (!preflight.hasCoolifyToken || !coolifyUrl.trim())));
  const desktopNeedsGithub = isDesktop && (isDesktopCloud || uploadLocalToGithub);
  const missingRequiredTokens = isDesktop
    ? Boolean(preflight && desktopNeedsGithub && !preflight.hasGithubToken)
    : isMobile
    ? Boolean(
        preflight &&
          (isMobileGithubCi ? !preflight.hasGithubToken : !preflight.hasExpoToken)
      )
    : Boolean(preflight && (!preflight.hasGithubToken || missingProviderToken));
  const needsNeonToken = !isDesktop && !isMobile && preflight?.hasPrisma && dbMode === 'neon' && !preflight?.hasNeonToken;
  const invalidCustomDb =
    !isDesktop &&
    !isMobile &&
    preflight?.hasPrisma &&
    dbMode === 'custom_url' &&
    !customDatabaseUrl.trim().startsWith('postgres://') &&
    !customDatabaseUrl.trim().startsWith('postgresql://');
  const validDesktopVersion = /^\d+\.\d+\.\d+(-[a-zA-Z0-9.-]+)?$/.test(releaseVersion.trim().replace(/^v/i, ''));

  const canStart = isDesktop
    ? !loadingPreflight &&
      !isPublishing &&
      preflight &&
      !missingRequiredTokens &&
      validDesktopVersion &&
      (!desktopNeedsGithub || repoName.trim().length > 0) &&
      (!isDesktopCloud || desktopPlatforms.length > 0)
    : isMobile
    ? !loadingPreflight &&
      !isPublishing &&
      preflight &&
      !missingRequiredTokens &&
      validDesktopVersion &&
      mobileBundleId.trim().length > 0 &&
      (!isMobileGithubCi || repoName.trim().length > 0)
    : !loadingPreflight &&
      !isPublishing &&
      preflight &&
      !missingRequiredTokens &&
      !needsNeonToken &&
      !invalidCustomDb &&
      repoName.trim().length > 0;

  const handleCopy = async (text, key) => {
    try {
      await navigator.clipboard.writeText(text);
      setCopiedKey(key);
      setTimeout(() => setCopiedKey(null), 1600);
    } catch (e) {
      console.warn('Clipboard copy failed:', e);
    }
  };

  const handlePublish = async () => {
    if (!canStart) return;
    setIsPublishing(true);
    setPublishError(null);
    setPublishResult(null);
    setDomainVerifyInfo(null);
    setProgress({ step: 'prepare', percent: 5, message: 'Starting 1-Click Full-Stack Publish...' });

    try {
      const result = await window.electronAPI.publish.runFullStack({
        projectId: project.id,
        repoName: repoName.trim(),
        isPrivateRepo,
        dbMode: preflight.hasPrisma ? dbMode : 'skip',
        customDatabaseUrl: dbMode === 'custom_url' ? customDatabaseUrl.trim() : null,
        neonRegion,
        runPrismaPush: preflight.hasPrisma && dbMode !== 'skip' && runPrismaPush,
        allowDestructivePush: Boolean(preflight.hasPrisma && dbMode !== 'skip' && allowDestructivePush),
        customDomain: customDomain.trim() || null,
        attachWildcardSubdomain: Boolean(customDomain.trim() && attachWildcardSubdomain),
        autoCloudflareDns: Boolean(customDomain.trim() && autoCloudflareDns && preflight.hasCloudflareToken),
        syncLocalEnvKeys,
        vercelTeamId: vercelTeamId.trim() || null,
        upstashRedisRestUrl: upstashUrl.trim() || null,
        upstashRedisRestToken: upstashToken.trim() || null,
        redisUrl: redisUrl.trim() || null,
        blobReadWriteToken: blobReadWriteToken.trim() || null,
        bootstrapAdminEmail: bootstrapAdminEmail.trim() || null,
        bootstrapAdminPassword: bootstrapAdminPassword.trim() || null,
        googleClientId: googleClientId.trim() || null,
        googleClientSecret: googleClientSecret.trim() || null,
        githubId: githubClientId.trim() || null,
        githubSecret: githubClientSecret.trim() || null,
        deployProvider,
        vpsRegion: isVmVps || deployProvider === 'fly' ? vpsRegion : null,
        vpsSize: isVmVps ? vpsSize : null,
        includeLocalRedis: Boolean(isVmVps && includeLocalRedis),
        coolifyUrl: deployProvider === 'coolify' ? coolifyUrl.trim() || null : null,
        coolifyProjectUuid: deployProvider === 'coolify' ? coolifyProjectUuid.trim() || null : null,
        coolifyServerUuid: deployProvider === 'coolify' ? coolifyServerUuid.trim() || null : null,
        desktopMode: isDesktop ? (isDesktopLocal ? 'local_build' : 'github_actions') : null,
        releaseVersion: isDesktop || isMobile ? releaseVersion.trim().replace(/^v/i, '') : null,
        desktopPlatforms: isDesktopCloud ? desktopPlatforms : [],
        enableAutoUpdater: Boolean(isDesktop && enableAutoUpdater),
        uploadLocalToGithubRelease: Boolean(isDesktopLocal && uploadLocalToGithub),
        mobileMode: isMobile ? deployProvider : null,
        mobilePlatform: isMobile ? mobilePlatform : null,
        mobileBundleId: isMobile ? mobileBundleId.trim() : null,
        mobileOtaChannel: isMobileOta ? mobileOtaChannel.trim() || 'preview' : null,
        mobileOtaMessage: isMobileOta ? mobileOtaMessage.trim() || 'OTA update via Axon Forge' : null,
        mobileAutoSubmit: Boolean((isMobileStore || isMobileGithubCi) && mobileAutoSubmit)
      });
      setPublishResult(result);
      if (typeof onPublished === 'function') {
        onPublished(result);
      }
    } catch (err) {
      const msg = typeof err === 'string' ? err : err?.message || String(err);
      setPublishError(msg);
    } finally {
      setIsPublishing(false);
    }
  };

  const handleVerifyDomain = async (domainOverride = null) => {
    const targetDomain = (domainOverride || customDomain || preflight?.existingState?.customDomain || '').trim();
    if (!targetDomain) return;
    setIsVerifyingDomain(true);
    try {
      const res = await window.electronAPI.publish.verifyDomain(
        project.id,
        targetDomain,
        vercelTeamId.trim() || null
      );
      setDomainVerifyInfo(res);
      if (publishResult) {
        setPublishResult((prev) =>
          prev
            ? {
                ...prev,
                domainVerified: res.verified,
                dnsRecords: res.dnsRecords?.length ? res.dnsRecords : prev.dnsRecords
              }
            : prev
        );
      }
      if (typeof onPublished === 'function') {
        onPublished(res);
      }
    } catch (err) {
      setDomainVerifyInfo({
        success: false,
        verified: false,
        misconfigured: true,
        domain: targetDomain,
        dnsRecords: [],
        message: typeof err === 'string' ? err : err?.message || String(err)
      });
    } finally {
      setIsVerifyingDomain(false);
    }
  };

  const openExternal = (url) => {
    if (!url) return;
    window.electronAPI.shell.openExternal(url);
  };

  const currentStepIdx = PIPELINE_STEPS.findIndex((s) => s.key === progress.step);

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/80 backdrop-blur-sm p-4">
      <div className="w-full max-w-2xl max-h-[90vh] flex flex-col rounded-2xl bg-slate-900 border border-slate-700/80 shadow-2xl overflow-hidden">
        {/* Header */}
        <div className="flex items-center justify-between px-6 py-4 border-b border-slate-800 bg-slate-900/90">
          <div className="flex items-center gap-3">
            <div className="w-10 h-10 rounded-xl bg-indigo-500/15 border border-indigo-500/30 flex items-center justify-center">
              <Rocket className="w-5 h-5 text-indigo-400" />
            </div>
            <div>
              <h2 className="text-lg font-semibold text-white">
                {isDesktop
                  ? `Desktop Release (${preflight?.projectKind === 'tauri' ? 'Tauri v2' : 'Electron'})`
                  : isMobile
                  ? 'Mobile Release (Expo EAS)'
                  : '1-Click Full-Stack Publish'}
              </h2>
              <p className="text-xs text-slate-400">
                {isDesktop
                  ? 'Cross-Platform GitHub Actions Release or Local Native Installer Build'
                  : isMobile
                  ? 'Preview APK + QR Code, Instant OTA Updates, Store Builds (AAB / IPA) & GitHub CI'
                  : 'GitHub + PostgreSQL (Neon) + Prisma Push + Vercel + Custom Domain'}
              </p>
            </div>
          </div>
          <button
            onClick={onClose}
            disabled={isPublishing}
            className="p-2 rounded-lg text-slate-400 hover:text-white hover:bg-slate-800 transition-colors disabled:opacity-40"
            title="Close"
          >
            <X className="w-5 h-5" />
          </button>
        </div>

        {/* Body */}
        <div className="flex-1 overflow-y-auto px-6 py-5 space-y-5">
          {loadingPreflight ? (
            <div className="flex items-center justify-center py-12 text-slate-400 gap-3">
              <Loader2 className="w-5 h-5 animate-spin text-indigo-400" />
              <span>Checking tokens, Prisma schema, and local environment...</span>
            </div>
          ) : preflightError ? (
            <div className="p-4 rounded-xl bg-rose-500/10 border border-rose-500/30 text-rose-300 text-sm flex items-start gap-3">
              <AlertCircle className="w-5 h-5 shrink-0 mt-0.5" />
              <div>
                <p className="font-medium">Preflight failed</p>
                <p className="text-xs opacity-90 mt-1">{preflightError}</p>
              </div>
            </div>
          ) : (
            <>
              {/* Token Readiness Strip */}
              {preflight && (
                <div className="p-4 rounded-xl bg-slate-800/50 border border-slate-700/60 space-y-3">
                  <div className="flex items-center justify-between gap-2 flex-wrap">
                    <span className="text-xs font-semibold uppercase tracking-wider text-slate-400 flex items-center gap-1.5">
                      <ShieldCheck className="w-4 h-4 text-indigo-400" />
                      Connected Integrations
                    </span>
                    <button
                      onClick={() => {
                        onClose();
                        navigate('/settings');
                      }}
                      className="text-xs text-indigo-400 hover:text-indigo-300 inline-flex items-center gap-1"
                    >
                      <Settings className="w-3.5 h-3.5" />
                      Configure Tokens
                    </button>
                  </div>
                  <div className="flex flex-wrap gap-2">
                    {isMobile ? (
                      <>
                        <TokenChip label="Expo (EAS)" ok={Boolean(preflight.hasExpoToken)} required={!isMobileGithubCi} />
                        <TokenChip label="GitHub" ok={preflight.hasGithubToken} required={isMobileGithubCi} />
                      </>
                    ) : (
                      <>
                        <TokenChip label="GitHub" ok={preflight.hasGithubToken} required={!isDesktop || desktopNeedsGithub} />
                        {!isDesktop && deployProvider === 'vercel' && (
                          <TokenChip label="Vercel" ok={preflight.hasVercelToken} required />
                        )}
                        {!isDesktop && deployProvider === 'hetzner' && (
                          <TokenChip label="Hetzner Cloud" ok={preflight.hasHetznerToken} required />
                        )}
                        {!isDesktop && deployProvider === 'digitalocean' && (
                          <TokenChip label="DigitalOcean" ok={preflight.hasDigitaloceanToken} required />
                        )}
                        {!isDesktop && deployProvider === 'coolify' && (
                          <TokenChip label="Coolify API" ok={preflight.hasCoolifyToken} required />
                        )}
                        {!isDesktop && deployProvider === 'aws_lightsail' && (
                          <TokenChip label="AWS IAM Keys" ok={Boolean(preflight.hasAwsCredentials)} required />
                        )}
                        {!isDesktop && deployProvider === 'vultr' && (
                          <TokenChip label="Vultr API" ok={Boolean(preflight.hasVultrToken)} required />
                        )}
                        {!isDesktop && deployProvider === 'fly' && (
                          <TokenChip label="Fly.io API" ok={Boolean(preflight.hasFlyToken)} required />
                        )}
                        {!isDesktop && preflight.hasPrisma && (
                          <TokenChip label="Neon PostgreSQL" ok={preflight.hasNeonToken} />
                        )}
                        {!isDesktop && <TokenChip label="Cloudflare Auto-DNS" ok={preflight.hasCloudflareToken} />}
                      </>
                    )}
                  </div>
                  {preflight.isExpo && (
                    <p className="text-xs text-amber-300 bg-amber-500/10 border border-amber-500/20 rounded-lg px-3 py-2">
                      Expo project detected — Vercel will deploy the web bundle (`expo export`) if configured. Native iOS/Android builds use EAS.
                    </p>
                  )}
                </div>
              )}

              {/* Compliance & Legal Readiness Card (only shown when project has active compliance rules) */}
              {preflight?.complianceSummary?.active && !isPublishing && (
                <div className="p-4 rounded-xl bg-amber-500/10 border border-amber-500/25 space-y-2.5">
                  <div className="flex items-center justify-between gap-2 flex-wrap">
                    <span className="text-xs font-semibold uppercase tracking-wider text-amber-300 flex items-center gap-1.5">
                      <ShieldCheck className="w-4 h-4 text-amber-400" />
                      Compliance & Legal Readiness
                    </span>
                    <span className="text-[11px] px-2 py-0.5 rounded-full bg-slate-900/70 border border-amber-500/30 text-amber-200">
                      {preflight.complianceSummary.source === 'manifest' ? 'Manifest Policy' : 'Auto-Detected'}
                    </span>
                  </div>
                  <div className="flex flex-wrap gap-1.5">
                    {preflight.complianceSummary.ageGateEnabled && (
                      <span className="px-2 py-0.5 rounded bg-emerald-500/15 border border-emerald-500/30 text-[11px] text-emerald-300">
                        {preflight.complianceSummary.ageGateMinAge}+ Age Gate Active
                      </span>
                    )}
                    {preflight.complianceSummary.cookieConsent && (
                      <span className="px-2 py-0.5 rounded bg-emerald-500/15 border border-emerald-500/30 text-[11px] text-emerald-300">
                        GDPR Cookie Banner
                      </span>
                    )}
                    {preflight.complianceSummary.registerConsentCheckbox && (
                      <span className="px-2 py-0.5 rounded bg-emerald-500/15 border border-emerald-500/30 text-[11px] text-emerald-300">
                        Register Consent Checkbox
                      </span>
                    )}
                    {preflight.complianceSummary.disclaimers?.map((d) => (
                      <span
                        key={d}
                        className="px-2 py-0.5 rounded bg-indigo-500/15 border border-indigo-500/30 text-[11px] text-indigo-200 capitalize"
                      >
                        {d} Disclaimer
                      </span>
                    ))}
                  </div>
                  {preflight.complianceSummary.notices?.length > 0 && (
                    <ul className="list-disc list-inside text-[11px] text-amber-100/85 space-y-0.5">
                      {preflight.complianceSummary.notices.map((n, idx) => (
                        <li key={idx}>{n}</li>
                      ))}
                    </ul>
                  )}
                </div>
              )}

              {/* Live Progress View */}
              {isPublishing && (
                <div className="p-5 rounded-xl bg-indigo-950/35 border border-indigo-500/30 space-y-4">
                  <div className="flex items-center justify-between">
                    <span className="text-sm font-semibold text-white flex items-center gap-2">
                      <Loader2 className="w-4 h-4 animate-spin text-indigo-400" />
                      Publishing to Production...
                    </span>
                    <span className="text-sm font-mono font-semibold text-indigo-300">
                      {progress.percent}%
                    </span>
                  </div>

                  <div className="w-full h-2.5 bg-slate-900 rounded-full overflow-hidden">
                    <div
                      className="h-full bg-gradient-to-r from-indigo-500 to-emerald-400 transition-all duration-500"
                      style={{ width: `${Math.max(4, progress.percent)}%` }}
                    />
                  </div>

                  <div className="grid grid-cols-7 gap-1">
                    {PIPELINE_STEPS.map((st, idx) => {
                      const done = progress.step === 'complete' || (currentStepIdx >= 0 && idx < currentStepIdx);
                      const active = idx === currentStepIdx;
                      return (
                        <div
                          key={st.key}
                          className={`text-center py-1 rounded text-[11px] font-medium border ${
                            done
                              ? 'bg-emerald-500/15 border-emerald-500/30 text-emerald-300'
                              : active
                              ? 'bg-indigo-500/25 border-indigo-400/50 text-indigo-200 animate-pulse'
                              : 'bg-slate-900/60 border-slate-800 text-slate-500'
                          }`}
                        >
                          {st.label}
                        </div>
                      );
                    })}
                  </div>

                  <p className="text-xs text-slate-300 font-mono">
                    {progress.message || 'Working...'}
                  </p>
                </div>
              )}

              {/* Publish Error */}
              {publishError && !isPublishing && (
                <div className="p-4 rounded-xl bg-rose-500/10 border border-rose-500/30 text-rose-300 text-sm flex items-start gap-3">
                  <AlertCircle className="w-5 h-5 shrink-0 mt-0.5 text-rose-400" />
                  <div className="space-y-1">
                    <p className="font-semibold">Publish Failed</p>
                    <p className="text-xs leading-relaxed break-words">{publishError}</p>
                  </div>
                </div>
              )}

              {/* Publish Success Result */}
              {publishResult && !isPublishing && (
                <div className="space-y-4">
                  <div className="p-5 rounded-xl bg-emerald-500/10 border border-emerald-500/30 space-y-4">
                    <div className="flex items-center gap-2.5 text-emerald-300">
                      <CheckCircle2 className="w-6 h-6 text-emerald-400" />
                      <div>
                        <h3 className="font-semibold text-white">
                          {publishResult.deployProvider === 'desktop_github'
                            ? 'Desktop Cloud Release Triggered!'
                            : publishResult.deployProvider === 'desktop_local'
                            ? 'Local Desktop Build Complete!'
                            : publishResult.deployProvider === 'expo_eas_ota'
                            ? 'EAS OTA Update Published!'
                            : publishResult.deployProvider?.startsWith('expo_eas_')
                            ? 'Expo EAS Build Queued!'
                            : publishResult.deployProvider === 'expo_github_ci'
                            ? 'Mobile GitHub Actions Triggered!'
                            : 'Published Successfully!'}
                        </h3>
                        <p className="text-xs text-emerald-200/80">
                          {publishResult.deployProvider === 'desktop_github'
                            ? 'GitHub Actions is compiling cross-platform installers and publishing your release.'
                            : publishResult.deployProvider === 'desktop_local'
                            ? 'Your native installer build finished cleanly.'
                            : publishResult.deployProvider === 'expo_eas_ota'
                            ? 'Instant JS/UI update pushed to your Expo update branch.'
                            : publishResult.deployProvider?.startsWith('expo_eas_')
                            ? 'Expo EAS cloud runners are building your mobile binary.'
                            : publishResult.deployProvider === 'expo_github_ci'
                            ? 'GitHub Actions workflow started — make sure EXPO_TOKEN is configured in repo secrets.'
                            : `Your full-stack app is live on ${publishResult.deployProvider || 'Vercel'}${publishResult.neonProjectId ? ' with Neon PostgreSQL' : ''}.`}
                        </p>
                      </div>
                    </div>

                    <div className="flex flex-wrap gap-2">
                      {publishResult.actionsUrl && (
                        <button
                          onClick={() => openExternal(publishResult.actionsUrl)}
                          className="btn-primary text-xs py-2 px-3 inline-flex items-center gap-1.5"
                        >
                          <Rocket className="w-4 h-4" />
                          View GitHub Actions Build
                          <ExternalLink className="w-3.5 h-3.5" />
                        </button>
                      )}
                      {publishResult.easBuildUrl && (
                        <button
                          onClick={() => openExternal(publishResult.easBuildUrl)}
                          className="btn-success text-xs py-2 px-3 inline-flex items-center gap-1.5"
                        >
                          <Smartphone className="w-4 h-4" />
                          Open EAS Build
                          <ExternalLink className="w-3.5 h-3.5" />
                        </button>
                      )}
                      {publishResult.easUpdateUrl && (
                        <button
                          onClick={() => openExternal(publishResult.easUpdateUrl)}
                          className="btn-success text-xs py-2 px-3 inline-flex items-center gap-1.5"
                        >
                          <Smartphone className="w-4 h-4" />
                          Open EAS Update
                          <ExternalLink className="w-3.5 h-3.5" />
                        </button>
                      )}
                      {publishResult.releaseUrl && (
                        <button
                          onClick={() => openExternal(publishResult.releaseUrl)}
                          className="btn-success text-xs py-2 px-3 inline-flex items-center gap-1.5"
                        >
                          <Package className="w-4 h-4" />
                          Open GitHub Release
                          <ExternalLink className="w-3.5 h-3.5" />
                        </button>
                      )}
                      {publishResult.deployUrl && !publishResult.releaseUrl && (
                        <button
                          onClick={() => openExternal(publishResult.deployUrl)}
                          className="btn-success text-xs py-2 px-3 inline-flex items-center gap-1.5"
                        >
                          <Globe className="w-4 h-4" />
                          Open Live Site
                          <ExternalLink className="w-3.5 h-3.5" />
                        </button>
                      )}
                      {publishResult.customDomainUrl && (
                        <button
                          onClick={() => openExternal(publishResult.customDomainUrl)}
                          className="btn-primary text-xs py-2 px-3 inline-flex items-center gap-1.5"
                        >
                          <Sparkles className="w-4 h-4" />
                          {publishResult.customDomainUrl.replace(/^https?:\/\//, '')}
                          <ExternalLink className="w-3.5 h-3.5" />
                        </button>
                      )}
                      {publishResult.githubUrl && (
                        <button
                          onClick={() => openExternal(publishResult.githubUrl)}
                          className="btn-secondary text-xs py-2 px-3 inline-flex items-center gap-1.5"
                        >
                          <Github className="w-4 h-4" />
                          GitHub Repo
                          <ExternalLink className="w-3.5 h-3.5" />
                        </button>
                      )}
                    </div>

                    {/* Metadata badges */}
                    <div className="flex flex-wrap gap-2 pt-1 text-xs">
                      {publishResult.deployProvider && (
                        <span className="px-2.5 py-1 rounded-md bg-indigo-500/15 border border-indigo-500/30 text-indigo-300 capitalize">
                          Provider: {publishResult.deployProvider}
                        </span>
                      )}
                      {publishResult.serverIp && (
                        <button
                          type="button"
                          onClick={() => handleCopy(publishResult.serverIp, 'srv-ip')}
                          className="px-2.5 py-1 rounded-md bg-slate-900/70 border border-slate-700 text-slate-200 inline-flex items-center gap-1.5 font-mono"
                          title="Copy server IP"
                        >
                          IP: {publishResult.serverIp}
                          {copiedKey === 'srv-ip' ? (
                            <Check className="w-3 h-3 text-emerald-400" />
                          ) : (
                            <Copy className="w-3 h-3 text-slate-400" />
                          )}
                        </button>
                      )}
                      {publishResult.neonProjectId && (
                        <span className="px-2.5 py-1 rounded-md bg-slate-900/70 border border-slate-700 text-slate-300">
                          Neon DB: <span className="font-mono text-emerald-300">{publishResult.neonProjectId}</span>
                        </span>
                      )}
                      {publishResult.prismaPushed && (
                        <span className="px-2.5 py-1 rounded-md bg-emerald-500/15 border border-emerald-500/30 text-emerald-300">
                          Prisma Schema Synced
                        </span>
                      )}
                      {publishResult.cloudflareDnsConfigured && (
                        <span className="px-2.5 py-1 rounded-md bg-sky-500/15 border border-sky-500/30 text-sky-300">
                          Cloudflare DNS Auto-Configured
                        </span>
                      )}
                      {publishResult.healthCheck?.checked && (
                        publishResult.healthCheck.ok && publishResult.healthCheck.dbStatus === 'connected' ? (
                          <span
                            className="px-2.5 py-1 rounded-md bg-emerald-500/15 border border-emerald-500/30 text-emerald-300 inline-flex items-center gap-1"
                            title={publishResult.healthCheck.message}
                          >
                            <CheckCircle2 className="w-3 h-3" />
                            App + DB Healthy
                          </span>
                        ) : publishResult.healthCheck.ok && publishResult.healthCheck.dbStatus === 'not_configured' ? (
                          <span
                            className="px-2.5 py-1 rounded-md bg-amber-500/15 border border-amber-500/30 text-amber-300 inline-flex items-center gap-1"
                            title={publishResult.healthCheck.message}
                          >
                            <AlertCircle className="w-3 h-3" />
                            App Live — DB Not Configured
                          </span>
                        ) : publishResult.healthCheck.ok ? (
                          <span
                            className="px-2.5 py-1 rounded-md bg-emerald-500/15 border border-emerald-500/30 text-emerald-300 inline-flex items-center gap-1"
                            title={publishResult.healthCheck.message}
                          >
                            <CheckCircle2 className="w-3 h-3" />
                            App Healthy
                          </span>
                        ) : (
                          <span
                            className="px-2.5 py-1 rounded-md bg-rose-500/15 border border-rose-500/30 text-rose-300 inline-flex items-center gap-1"
                            title={publishResult.healthCheck.message}
                          >
                            <AlertCircle className="w-3 h-3" />
                            Health Warning: {publishResult.healthCheck.dbStatus}
                          </span>
                        )
                      )}
                    </div>

                    {publishResult.healthCheck?.checked &&
                      (!publishResult.healthCheck.ok || publishResult.healthCheck.dbStatus === 'not_configured') && (
                        <p className="text-[11px] text-amber-200/90 bg-amber-500/10 border border-amber-500/20 rounded-lg px-3 py-2">
                          <span className="font-semibold">Health check (/api/health):</span>{' '}
                          {publishResult.healthCheck.message}
                        </p>
                      )}

                    {publishResult.easQrUrl && (
                      <div className="pt-2 flex flex-col sm:flex-row items-center gap-4 p-3 rounded-xl bg-slate-950/60 border border-slate-700/70">
                        <img
                          src={`https://api.qrserver.com/v1/create-qr-code/?size=160x160&data=${encodeURIComponent(publishResult.easQrUrl)}`}
                          alt="Expo EAS QR Code"
                          className="w-28 h-28 rounded-lg bg-white p-1.5 shrink-0"
                        />
                        <div className="space-y-1.5 text-center sm:text-left flex-1 min-w-0">
                          <p className="text-xs font-semibold text-white inline-flex items-center gap-1.5">
                            <QrCode className="w-4 h-4 text-emerald-400" />
                            Scan to Install / Inspect on Phone
                          </p>
                          <p className="text-[11px] text-slate-400 break-all font-mono">{publishResult.easQrUrl}</p>
                          <button
                            type="button"
                            onClick={() => handleCopy(publishResult.easQrUrl, 'eas-qr')}
                            className="btn-secondary text-[11px] py-1 px-2.5 inline-flex items-center gap-1"
                          >
                            {copiedKey === 'eas-qr' ? <Check className="w-3 h-3 text-emerald-400" /> : <Copy className="w-3 h-3" />}
                            {copiedKey === 'eas-qr' ? 'Copied' : 'Copy Link'}
                          </button>
                        </div>
                      </div>
                    )}

                    {publishResult.localArtifacts?.length > 0 && (
                      <div className="pt-1 space-y-1.5">
                        <p className="text-[11px] font-semibold text-emerald-300">
                          Built Installer Artifacts ({publishResult.localArtifacts.length}):
                        </p>
                        {publishResult.localArtifacts.map((art, i) => (
                          <div
                            key={i}
                            className="flex items-center justify-between gap-2 bg-slate-950/70 border border-slate-700/80 rounded-lg px-2.5 py-1.5 text-[11px]"
                          >
                            <code className="text-slate-200 truncate flex-1">{art}</code>
                            <button
                              type="button"
                              onClick={() => handleCopy(art, `art-${i}`)}
                              className="p-1 rounded hover:bg-slate-800 text-slate-300 shrink-0"
                              title="Copy installer path"
                            >
                              {copiedKey === `art-${i}` ? (
                                <Check className="w-3.5 h-3.5 text-emerald-400" />
                              ) : (
                                <Copy className="w-3.5 h-3.5" />
                              )}
                            </button>
                          </div>
                        ))}
                      </div>
                    )}

                    {publishResult.envKeysSynced?.length > 0 && (
                      <div className="pt-1">
                        <p className="text-[11px] text-slate-400 mb-1.5">
                          Encrypted Vercel Environment Variables Synced:
                        </p>
                        <div className="flex flex-wrap gap-1.5">
                          {publishResult.envKeysSynced.map((k) => (
                            <span
                              key={k}
                              className="px-2 py-0.5 rounded bg-slate-900/80 border border-slate-700 font-mono text-[11px] text-indigo-300"
                            >
                              {k}
                            </span>
                          ))}
                        </div>
                      </div>
                    )}
                  </div>

                  {/* DNS Records & Verification Table */}
                  {(publishResult.dnsRecords?.length > 0 || publishResult.customDomainUrl) && (
                    <div className="p-4 rounded-xl bg-slate-800/60 border border-slate-700 space-y-3">
                      <div className="flex items-center justify-between gap-2 flex-wrap">
                        <div className="flex items-center gap-2">
                          <Globe className="w-4 h-4 text-indigo-400" />
                          <span className="text-sm font-semibold text-white">Custom Domain DNS & SSL</span>
                          {publishResult.domainVerified ? (
                            <span className="px-2 py-0.5 rounded-full text-[11px] bg-emerald-500/15 text-emerald-300 border border-emerald-500/30">
                              Verified
                            </span>
                          ) : (
                            <span className="px-2 py-0.5 rounded-full text-[11px] bg-amber-500/15 text-amber-300 border border-amber-500/30">
                              Pending DNS
                            </span>
                          )}
                        </div>
                        <button
                          onClick={() => handleVerifyDomain()}
                          disabled={isVerifyingDomain}
                          className="btn-secondary text-xs py-1.5 px-3 inline-flex items-center gap-1.5"
                        >
                          <RefreshCw className={`w-3.5 h-3.5 ${isVerifyingDomain ? 'animate-spin' : ''}`} />
                          Verify DNS & SSL
                        </button>
                      </div>

                      {domainVerifyInfo && (
                        <div
                          className={`p-2.5 rounded-lg text-xs border ${
                            domainVerifyInfo.verified && !domainVerifyInfo.misconfigured
                              ? 'bg-emerald-500/10 border-emerald-500/30 text-emerald-300'
                              : 'bg-amber-500/10 border-amber-500/30 text-amber-300'
                          }`}
                        >
                          {domainVerifyInfo.message}
                        </div>
                      )}

                      {publishResult.dnsRecords?.length > 0 && (
                        <div className="overflow-x-auto">
                          <table className="w-full text-left text-xs border-collapse">
                            <thead>
                              <tr className="border-b border-slate-700 text-slate-400">
                                <th className="py-1.5 pr-3">Type</th>
                                <th className="py-1.5 pr-3">Name / Host</th>
                                <th className="py-1.5 pr-3">Value / Target</th>
                                <th className="py-1.5 text-right">Copy</th>
                              </tr>
                            </thead>
                            <tbody>
                              {publishResult.dnsRecords.map((rec, i) => {
                                const cKey = `${rec.recordType}-${rec.name}-${i}`;
                                return (
                                  <tr key={cKey} className="border-b border-slate-800/80 last:border-0">
                                    <td className="py-2 pr-3 font-mono font-semibold text-indigo-300">
                                      {rec.recordType}
                                    </td>
                                    <td className="py-2 pr-3 font-mono text-slate-200">{rec.name}</td>
                                    <td className="py-2 pr-3 font-mono text-emerald-300 break-all">
                                      {rec.value}
                                    </td>
                                    <td className="py-2 text-right">
                                      <button
                                        onClick={() => handleCopy(rec.value, cKey)}
                                        className="p-1.5 rounded bg-slate-900 hover:bg-slate-700 text-slate-300"
                                        title="Copy value"
                                      >
                                        {copiedKey === cKey ? (
                                          <Check className="w-3.5 h-3.5 text-emerald-400" />
                                        ) : (
                                          <Copy className="w-3.5 h-3.5" />
                                        )}
                                      </button>
                                    </td>
                                  </tr>
                                );
                              })}
                            </tbody>
                          </table>
                        </div>
                      )}
                    </div>
                  )}

                  {/* Warnings */}
                  {publishResult.warnings?.length > 0 && (
                    <div className="p-3.5 rounded-xl bg-amber-500/10 border border-amber-500/20 space-y-1">
                      <p className="text-xs font-semibold text-amber-300">Preparation & Publish Notes</p>
                      <ul className="list-disc list-inside text-xs text-amber-200/85 space-y-0.5">
                        {publishResult.warnings.map((w, idx) => (
                          <li key={idx}>{w}</li>
                        ))}
                      </ul>
                    </div>
                  )}
                </div>
              )}

              {/* Configuration Form (visible before publish or for re-publish) */}
              {preflight && !isPublishing && !publishResult && isDesktop && (
                <div className="space-y-5">
                  {/* Desktop Mode Selector */}
                  <div className="space-y-2.5">
                    <label className="text-sm font-medium text-white flex items-center gap-2">
                      <Monitor className="w-4 h-4 text-indigo-400" />
                      Release Mode ({preflight.projectKind === 'tauri' ? 'Tauri v2' : 'Electron'})
                    </label>
                    <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                      {DESKTOP_MODES.map((m) => {
                        const active = deployProvider === m.id;
                        const infoOpen = openDesktopInfo === m.id;
                        return (
                          <div
                            key={m.id}
                            onClick={() => setDeployProvider(m.id)}
                            className={`relative p-3.5 rounded-xl border transition-all cursor-pointer ${
                              active
                                ? 'bg-indigo-500/15 border-indigo-400/70 text-white shadow-sm'
                                : 'bg-slate-900/60 border-slate-800 text-slate-300 hover:border-slate-700'
                            }`}
                          >
                            <div className="flex items-start justify-between gap-2">
                              <div>
                                <div className="text-sm font-semibold">{m.name}</div>
                                <div className="text-[11px] text-slate-400 mt-0.5">{m.summary}</div>
                              </div>
                              <button
                                type="button"
                                onClick={(e) => {
                                  e.stopPropagation();
                                  setOpenDesktopInfo(infoOpen ? null : m.id);
                                }}
                                className="p-1 rounded-full text-slate-400 hover:text-indigo-300 hover:bg-slate-800/80 transition-colors"
                                title={`About ${m.name}`}
                              >
                                <Info className="w-3.5 h-3.5" />
                              </button>
                            </div>
                            <div className="mt-2 inline-block px-2 py-0.5 rounded bg-slate-950/60 border border-slate-700/70 text-[10px] font-mono text-emerald-300">
                              {m.cost}
                            </div>
                            {infoOpen && (
                              <div
                                onClick={(e) => e.stopPropagation()}
                                className="mt-2.5 p-2.5 rounded-lg bg-slate-950/85 border border-indigo-500/30 text-[11px] text-slate-300 space-y-1.5"
                              >
                                <p>
                                  <strong className="text-indigo-300">Best for:</strong> {m.info.bestFor}
                                </p>
                                <ul className="list-disc list-inside text-slate-400 space-y-0.5">
                                  {m.info.pros.map((pro, idx) => (
                                    <li key={idx}>{pro}</li>
                                  ))}
                                </ul>
                                <p className="text-amber-300/90">
                                  <strong>Note:</strong> {m.info.tradeoff}
                                </p>
                              </div>
                            )}
                          </div>
                        );
                      })}
                    </div>
                  </div>

                  {/* Release Version */}
                  <div className="p-4 rounded-xl bg-slate-800/40 border border-slate-700/70 space-y-3">
                    <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                      <div className="space-y-1.5">
                        <label className="text-xs font-medium text-slate-300">Release Version (SemVer)</label>
                        <input
                          type="text"
                          value={releaseVersion}
                          onChange={(e) => setReleaseVersion(e.target.value)}
                          placeholder="0.1.0"
                          className="input w-full font-mono text-sm"
                        />
                        {!validDesktopVersion && (
                          <p className="text-[11px] text-rose-400">Use format MAJOR.MINOR.PATCH (e.g. 0.1.0)</p>
                        )}
                      </div>
                      {(isDesktopCloud || uploadLocalToGithub) && (
                        <div className="space-y-1.5">
                          <label className="text-xs font-medium text-slate-300">GitHub Repository Name</label>
                          <input
                            type="text"
                            value={repoName}
                            onChange={(e) => setRepoName(e.target.value)}
                            placeholder="my-desktop-app"
                            className="input w-full font-mono text-sm"
                          />
                        </div>
                      )}
                    </div>

                    {(isDesktopCloud || uploadLocalToGithub) && (
                      <label className="inline-flex items-center gap-2 text-xs text-slate-300 cursor-pointer">
                        <input
                          type="checkbox"
                          checked={isPrivateRepo}
                          onChange={(e) => setIsPrivateRepo(e.target.checked)}
                          className="rounded border-slate-600 bg-slate-900 text-indigo-500"
                        />
                        {isPrivateRepo ? <Lock className="w-3.5 h-3.5 text-amber-400" /> : <Unlock className="w-3.5 h-3.5 text-emerald-400" />}
                        Private GitHub Repository
                      </label>
                    )}
                  </div>

                  {/* Cloud CI Target OS Checkboxes & Auto-Updater */}
                  {isDesktopCloud && (
                    <div className="p-4 rounded-xl bg-slate-800/40 border border-slate-700/70 space-y-3">
                      <label className="text-sm font-medium text-white block">Target Operating Systems</label>
                      <div className="grid grid-cols-3 gap-2">
                        {DESKTOP_PLATFORM_OPTIONS.map((opt) => {
                          const checked = desktopPlatforms.includes(opt.id);
                          return (
                            <button
                              key={opt.id}
                              type="button"
                              onClick={() =>
                                setDesktopPlatforms((prev) =>
                                  prev.includes(opt.id) ? prev.filter((x) => x !== opt.id) : [...prev, opt.id]
                                )
                              }
                              className={`p-2.5 rounded-lg border text-left transition-all ${
                                checked
                                  ? 'bg-indigo-500/20 border-indigo-400/70 text-white'
                                  : 'bg-slate-900/60 border-slate-800 text-slate-400 hover:border-slate-700'
                              }`}
                            >
                              <div className="text-xs font-semibold">{opt.label}</div>
                              <div className="text-[10px] opacity-75 font-mono">{opt.ext}</div>
                            </button>
                          );
                        })}
                      </div>
                      {desktopPlatforms.length === 0 && (
                        <p className="text-[11px] text-rose-400">Select at least one operating system.</p>
                      )}

                      <div className="pt-2 border-t border-slate-700/60 space-y-2">
                        <div className="flex items-center justify-between gap-2">
                          <label className="inline-flex items-center gap-2 text-xs text-slate-200 cursor-pointer">
                            <input
                              type="checkbox"
                              checked={enableAutoUpdater}
                              onChange={(e) => setEnableAutoUpdater(e.target.checked)}
                              className="rounded border-slate-600 bg-slate-900 text-indigo-500"
                            />
                            Enable Auto-Updater endpoint (GitHub Releases)
                          </label>
                          <button
                            type="button"
                            onClick={() => setOpenDesktopInfo(openDesktopInfo === 'updater' ? null : 'updater')}
                            className="p-1 rounded-full text-slate-400 hover:text-indigo-300 hover:bg-slate-800/80"
                            title="About Auto-Updater"
                          >
                            <Info className="w-3.5 h-3.5" />
                          </button>
                        </div>
                        {openDesktopInfo === 'updater' && (
                          <p className="p-2.5 rounded-lg bg-slate-950/80 border border-indigo-500/25 text-[11px] text-slate-300">
                            {DESKTOP_EXTRA_INFO.autoUpdater}
                          </p>
                        )}

                        <div className="flex items-center justify-between gap-2 text-xs text-slate-400">
                          <span className="inline-flex items-center gap-1.5">
                            <KeyRound className="w-3.5 h-3.5 text-amber-400" />
                            Code Signing (optional GitHub Secrets)
                          </span>
                          <button
                            type="button"
                            onClick={() => setOpenDesktopInfo(openDesktopInfo === 'signing' ? null : 'signing')}
                            className="p-1 rounded-full text-slate-400 hover:text-indigo-300 hover:bg-slate-800/80"
                            title="About Code Signing"
                          >
                            <Info className="w-3.5 h-3.5" />
                          </button>
                        </div>
                        {openDesktopInfo === 'signing' && (
                          <p className="p-2.5 rounded-lg bg-slate-950/80 border border-amber-500/25 text-[11px] text-amber-100/85">
                            {DESKTOP_EXTRA_INFO.codeSigning}
                          </p>
                        )}
                      </div>
                    </div>
                  )}

                  {/* Local Build Extra Option */}
                  {isDesktopLocal && (
                    <div className="p-4 rounded-xl bg-slate-800/40 border border-slate-700/70 space-y-2">
                      <label className="inline-flex items-center gap-2 text-xs text-slate-200 cursor-pointer">
                        <input
                          type="checkbox"
                          checked={uploadLocalToGithub}
                          onChange={(e) => setUploadLocalToGithub(e.target.checked)}
                          className="rounded border-slate-600 bg-slate-900 text-indigo-500"
                        />
                        Upload built installers to a GitHub Release automatically
                      </label>
                      <p className="text-[11px] text-slate-400">
                        Compiles locally for your current OS ({preflight.projectKind === 'tauri' ? 'npm run tauri build' : 'npx electron-builder --publish never'}) and lists all generated installer paths.
                      </p>
                    </div>
                  )}
                </div>
              )}

              {/* Configuration Form (Mobile Expo EAS) */}
              {preflight && !isPublishing && !publishResult && isMobile && (
                <div className="space-y-5">
                  <div className="space-y-2.5">
                    <label className="text-sm font-medium text-white flex items-center gap-2">
                      <Smartphone className="w-4 h-4 text-indigo-400" />
                      Mobile Release Mode (Expo EAS)
                    </label>
                    <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                      {MOBILE_MODES.map((m) => {
                        const active = deployProvider === m.id;
                        const infoOpen = openMobileInfo === m.id;
                        return (
                          <div
                            key={m.id}
                            onClick={() => setDeployProvider(m.id)}
                            className={`relative p-3.5 rounded-xl border transition-all cursor-pointer ${
                              active
                                ? 'bg-indigo-500/15 border-indigo-400/70 text-white shadow-sm'
                                : 'bg-slate-900/60 border-slate-800 text-slate-300 hover:border-slate-700'
                            }`}
                          >
                            <div className="flex items-start justify-between gap-2">
                              <div>
                                <div className="text-sm font-semibold">{m.name}</div>
                                <div className="text-[11px] text-slate-400 mt-0.5">{m.summary}</div>
                              </div>
                              <button
                                type="button"
                                onClick={(e) => {
                                  e.stopPropagation();
                                  setOpenMobileInfo(infoOpen ? null : m.id);
                                }}
                                className="p-1 rounded-full text-slate-400 hover:text-indigo-300 hover:bg-slate-800/80 transition-colors"
                                title={`About ${m.name}`}
                              >
                                <Info className="w-3.5 h-3.5" />
                              </button>
                            </div>
                            <div className="mt-2 inline-block px-2 py-0.5 rounded bg-slate-950/60 border border-slate-700/70 text-[10px] font-mono text-emerald-300">
                              {m.cost}
                            </div>
                            {infoOpen && (
                              <div
                                onClick={(e) => e.stopPropagation()}
                                className="mt-2.5 p-2.5 rounded-lg bg-slate-950/85 border border-indigo-500/30 text-[11px] text-slate-300 space-y-1.5"
                              >
                                <p>
                                  <strong className="text-indigo-300">Best for:</strong> {m.info.bestFor}
                                </p>
                                <ul className="list-disc list-inside text-slate-400 space-y-0.5">
                                  {m.info.pros.map((pro, idx) => (
                                    <li key={idx}>{pro}</li>
                                  ))}
                                </ul>
                                <p className="text-amber-300/90">
                                  <strong>Note:</strong> {m.info.tradeoff}
                                </p>
                              </div>
                            )}
                          </div>
                        );
                      })}
                    </div>
                  </div>

                  {/* Version & Bundle ID */}
                  <div className="p-4 rounded-xl bg-slate-800/40 border border-slate-700/70 space-y-3">
                    <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                      <div className="space-y-1.5">
                        <label className="text-xs font-medium text-slate-300">App Version (SemVer)</label>
                        <input
                          type="text"
                          value={releaseVersion}
                          onChange={(e) => setReleaseVersion(e.target.value)}
                          placeholder="0.1.0"
                          className="input w-full font-mono text-sm"
                        />
                        {!validDesktopVersion && (
                          <p className="text-[11px] text-rose-400">Use format MAJOR.MINOR.PATCH (e.g. 0.1.0)</p>
                        )}
                      </div>
                      <div className="space-y-1.5">
                        <div className="flex items-center justify-between">
                          <label className="text-xs font-medium text-slate-300">Bundle / Package ID</label>
                          <button
                            type="button"
                            onClick={() => setOpenMobileInfo(openMobileInfo === 'bundleId' ? null : 'bundleId')}
                            className="p-0.5 rounded-full text-slate-400 hover:text-indigo-300"
                            title="About Bundle ID"
                          >
                            <Info className="w-3.5 h-3.5" />
                          </button>
                        </div>
                        <input
                          type="text"
                          value={mobileBundleId}
                          onChange={(e) => setMobileBundleId(e.target.value)}
                          placeholder="com.yourbrand.myapp"
                          className="input w-full font-mono text-sm"
                        />
                      </div>
                    </div>
                    {openMobileInfo === 'bundleId' && (
                      <p className="p-2.5 rounded-lg bg-slate-950/80 border border-indigo-500/25 text-[11px] text-slate-300">
                        {MOBILE_EXTRA_INFO.bundleId}
                      </p>
                    )}

                    {isMobileGithubCi && (
                      <div className="space-y-2 pt-2 border-t border-slate-700/60">
                        <label className="text-xs font-medium text-slate-300 block">GitHub Repository Name</label>
                        <input
                          type="text"
                          value={repoName}
                          onChange={(e) => setRepoName(e.target.value)}
                          placeholder="my-expo-app"
                          className="input w-full font-mono text-sm"
                        />
                        <label className="inline-flex items-center gap-2 text-xs text-slate-300 cursor-pointer">
                          <input
                            type="checkbox"
                            checked={isPrivateRepo}
                            onChange={(e) => setIsPrivateRepo(e.target.checked)}
                            className="rounded border-slate-600 bg-slate-900 text-indigo-500"
                          />
                          {isPrivateRepo ? <Lock className="w-3.5 h-3.5 text-amber-400" /> : <Unlock className="w-3.5 h-3.5 text-emerald-400" />}
                          Private GitHub Repository
                        </label>
                      </div>
                    )}
                  </div>

                  {/* Platform selector (non-OTA) or Channel/Message (OTA) */}
                  {isMobileOta ? (
                    <div className="p-4 rounded-xl bg-slate-800/40 border border-slate-700/70 space-y-3">
                      <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                        <div className="space-y-1.5">
                          <label className="text-xs font-medium text-slate-300">Update Channel / Branch</label>
                          <input
                            type="text"
                            value={mobileOtaChannel}
                            onChange={(e) => setMobileOtaChannel(e.target.value)}
                            placeholder="preview"
                            className="input w-full font-mono text-sm"
                          />
                        </div>
                        <div className="space-y-1.5">
                          <label className="text-xs font-medium text-slate-300">Release Message</label>
                          <input
                            type="text"
                            value={mobileOtaMessage}
                            onChange={(e) => setMobileOtaMessage(e.target.value)}
                            placeholder="UI & feature update"
                            className="input w-full text-sm"
                          />
                        </div>
                      </div>
                    </div>
                  ) : (
                    <div className="p-4 rounded-xl bg-slate-800/40 border border-slate-700/70 space-y-3">
                      <label className="text-sm font-medium text-white block">Target Mobile Platform</label>
                      <div className="grid grid-cols-3 gap-2">
                        {MOBILE_PLATFORM_OPTIONS.map((opt) => {
                          const active = mobilePlatform === opt.id;
                          return (
                            <button
                              key={opt.id}
                              type="button"
                              onClick={() => setMobilePlatform(opt.id)}
                              className={`p-2.5 rounded-lg border text-left transition-all ${
                                active
                                  ? 'bg-indigo-500/20 border-indigo-400/70 text-white'
                                  : 'bg-slate-900/60 border-slate-800 text-slate-400 hover:border-slate-700'
                              }`}
                            >
                              <div className="text-xs font-semibold">{opt.label}</div>
                              <div className="text-[10px] opacity-75 font-mono">{opt.ext}</div>
                            </button>
                          );
                        })}
                      </div>

                      {(isMobileStore || isMobileGithubCi) && (
                        <div className="pt-2 border-t border-slate-700/60 space-y-2">
                          <div className="flex items-center justify-between gap-2">
                            <label className="inline-flex items-center gap-2 text-xs text-slate-200 cursor-pointer">
                              <input
                                type="checkbox"
                                checked={mobileAutoSubmit}
                                onChange={(e) => setMobileAutoSubmit(e.target.checked)}
                                className="rounded border-slate-600 bg-slate-900 text-indigo-500"
                              />
                              Auto-submit to Play Store / TestFlight after build (--auto-submit)
                            </label>
                            <button
                              type="button"
                              onClick={() => setOpenMobileInfo(openMobileInfo === 'storeCreds' ? null : 'storeCreds')}
                              className="p-1 rounded-full text-slate-400 hover:text-indigo-300 hover:bg-slate-800/80"
                              title="About Store Credentials"
                            >
                              <Info className="w-3.5 h-3.5" />
                            </button>
                          </div>
                          {openMobileInfo === 'storeCreds' && (
                            <p className="p-2.5 rounded-lg bg-slate-950/80 border border-amber-500/25 text-[11px] text-amber-100/85">
                              {MOBILE_EXTRA_INFO.storeCredentials}
                            </p>
                          )}
                        </div>
                      )}
                    </div>
                  )}
                </div>
              )}

              {/* Configuration Form (Web Providers — Vercel / Hetzner / DigitalOcean / Coolify) */}
              {preflight && !isPublishing && !publishResult && !isDesktop && !isMobile && (
                <div className="space-y-5">
                  {/* 0. Deploy Target Selector (with subtle per-option info toggle) */}
                  <div className="space-y-2.5">
                    <label className="text-sm font-medium text-white flex items-center gap-2">
                      <Server className="w-4 h-4 text-indigo-400" />
                      Deploy Target
                    </label>
                    <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
                      {DEPLOY_PROVIDERS.map((p) => {
                        const active = deployProvider === p.id;
                        const infoOpen = openProviderInfo === p.id;
                        return (
                          <div
                            key={p.id}
                            className={`relative p-3 rounded-xl border transition-all cursor-pointer ${
                              active
                                ? 'bg-indigo-500/15 border-indigo-400/70 text-white shadow-sm'
                                : 'bg-slate-900/60 border-slate-800 text-slate-300 hover:border-slate-700'
                            }`}
                            onClick={() => {
                              setDeployProvider(p.id);
                              if (p.id === 'hetzner') {
                                setVpsRegion('fsn1');
                                setVpsSize('cx22');
                                if (preflight.hasPrisma && dbMode === 'neon' && !preflight.hasNeonToken) setDbMode('local_docker');
                              } else if (p.id === 'digitalocean') {
                                setVpsRegion('fra1');
                                setVpsSize('s-1vcpu-1gb');
                                if (preflight.hasPrisma && dbMode === 'neon' && !preflight.hasNeonToken) setDbMode('local_docker');
                              } else if (p.id === 'aws_lightsail') {
                                setVpsRegion('eu-central-1');
                                setVpsSize('micro_3_0');
                                if (preflight.hasPrisma && dbMode === 'neon' && !preflight.hasNeonToken) setDbMode('local_docker');
                              } else if (p.id === 'vultr') {
                                setVpsRegion('fra');
                                setVpsSize('vc2-1c-1gb');
                                if (preflight.hasPrisma && dbMode === 'neon' && !preflight.hasNeonToken) setDbMode('local_docker');
                              } else if (p.id === 'fly') {
                                setVpsRegion('fra');
                                if (dbMode === 'local_docker') setDbMode(preflight.hasNeonToken ? 'neon' : 'custom_url');
                              } else if (p.id === 'vercel' && dbMode === 'local_docker') {
                                setDbMode(preflight.hasNeonToken ? 'neon' : 'custom_url');
                              }
                            }}
                          >
                            <div className="flex items-start justify-between gap-1">
                              <span className="text-xs font-semibold leading-tight">{p.name}</span>
                              <button
                                type="button"
                                onClick={(e) => {
                                  e.stopPropagation();
                                  setOpenProviderInfo((cur) => (cur === p.id ? null : p.id));
                                }}
                                aria-label={`Info about ${p.name}`}
                                className={`p-0.5 rounded-full transition ${
                                  infoOpen
                                    ? 'text-indigo-300 bg-indigo-500/20'
                                    : 'text-slate-500 hover:text-slate-200'
                                }`}
                              >
                                <Info className="w-3.5 h-3.5" />
                              </button>
                            </div>
                            <div className="text-[10px] text-slate-400 mt-0.5">{p.summary}</div>
                            <div className="text-[10px] font-mono text-emerald-300/90 mt-1">{p.cost}</div>
                          </div>
                        );
                      })}
                    </div>

                    {openProviderInfo && (() => {
                      const sel = DEPLOY_PROVIDERS.find((x) => x.id === openProviderInfo);
                      if (!sel) return null;
                      return (
                        <div className="p-3 rounded-xl bg-slate-800/70 border border-slate-700/80 text-xs space-y-1.5">
                          <div className="flex items-center justify-between">
                            <span className="font-semibold text-white">
                              {sel.name} <span className="text-slate-400 font-normal">({sel.cost})</span>
                            </span>
                            <button
                              type="button"
                              onClick={() => setOpenProviderInfo(null)}
                              className="text-slate-400 hover:text-white"
                              aria-label="Close info"
                            >
                              <X className="w-3.5 h-3.5" />
                            </button>
                          </div>
                          <p className="text-slate-300">{sel.info.bestFor}</p>
                          <ul className="list-disc list-inside text-[11px] text-emerald-200/85 space-y-0.5">
                            {sel.info.pros.map((pr) => (
                              <li key={pr}>{pr}</li>
                            ))}
                          </ul>
                          <p className="text-[11px] text-amber-200/80">Trade-off: {sel.info.tradeoff}</p>
                        </div>
                      );
                    })()}

                    {/* Provider-specific server options */}
                    {(isVmVps || deployProvider === 'fly') && (
                      <div className="p-3.5 rounded-xl bg-slate-800/40 border border-slate-700/60 space-y-2.5">
                        <div className={`grid grid-cols-1 ${isVmVps ? 'sm:grid-cols-2' : ''} gap-2.5`}>
                          <div>
                            <label className="text-[11px] text-slate-400 block mb-1">Region</label>
                            <select
                              value={vpsRegion}
                              onChange={(e) => setVpsRegion(e.target.value)}
                              className="input w-full text-xs"
                            >
                              {(deployProvider === 'hetzner'
                                ? HETZNER_REGIONS
                                : deployProvider === 'digitalocean'
                                ? DO_REGIONS
                                : deployProvider === 'aws_lightsail'
                                ? AWS_REGIONS
                                : deployProvider === 'vultr'
                                ? VULTR_REGIONS
                                : FLY_REGIONS
                              ).map((r) => (
                                <option key={r.id} value={r.id}>{r.label}</option>
                              ))}
                            </select>
                          </div>
                          {isVmVps && (
                            <div>
                              <label className="text-[11px] text-slate-400 block mb-1">Server Size</label>
                              <select
                                value={vpsSize}
                                onChange={(e) => setVpsSize(e.target.value)}
                                className="input w-full text-xs"
                              >
                                {(deployProvider === 'hetzner'
                                  ? HETZNER_SIZES
                                  : deployProvider === 'digitalocean'
                                  ? DO_SIZES
                                  : deployProvider === 'aws_lightsail'
                                  ? AWS_BUNDLES
                                  : VULTR_PLANS
                                ).map((s) => (
                                  <option key={s.id} value={s.id}>{s.label}</option>
                                ))}
                              </select>
                            </div>
                          )}
                        </div>
                        {isVmVps && (
                          <label className="flex items-center gap-2 text-xs text-slate-300 cursor-pointer">
                            <input
                              type="checkbox"
                              checked={includeLocalRedis}
                              onChange={(e) => setIncludeLocalRedis(e.target.checked)}
                              className="rounded border-slate-600 bg-slate-900 text-indigo-500"
                            />
                            Include local Redis 7 container (€0 extra, sets <code className="text-indigo-300">REDIS_URL</code> automatically)
                          </label>
                        )}
                      </div>
                    )}

                    {deployProvider === 'coolify' && (
                      <div className="p-3.5 rounded-xl bg-slate-800/40 border border-slate-700/60 space-y-2">
                        <input
                          type="text"
                          value={coolifyUrl}
                          onChange={(e) => setCoolifyUrl(e.target.value)}
                          placeholder="Coolify URL (e.g. https://coolify.yourdomain.com)"
                          className="input w-full font-mono text-xs"
                        />
                        <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                          <input
                            type="text"
                            value={coolifyProjectUuid}
                            onChange={(e) => setCoolifyProjectUuid(e.target.value)}
                            placeholder="Project UUID (optional — auto-detects first)"
                            className="input w-full font-mono text-xs"
                          />
                          <input
                            type="text"
                            value={coolifyServerUuid}
                            onChange={(e) => setCoolifyServerUuid(e.target.value)}
                            placeholder="Server UUID (optional — auto-detects first)"
                            className="input w-full font-mono text-xs"
                          />
                        </div>
                      </div>
                    )}
                  </div>

                  {/* 1. GitHub Repository */}
                  <div className="space-y-2.5">
                    <label className="text-sm font-medium text-white flex items-center gap-2">
                      <Github className="w-4 h-4 text-slate-300" />
                      GitHub Repository
                    </label>
                    <div className="flex gap-2">
                      <input
                        type="text"
                        value={repoName}
                        onChange={(e) => setRepoName(e.target.value)}
                        placeholder="my-awesome-app"
                        className="input flex-1 font-mono text-sm"
                      />
                      <button
                        type="button"
                        onClick={() => setIsPrivateRepo((v) => !v)}
                        className={`px-3.5 py-2 rounded-lg text-xs font-medium border inline-flex items-center gap-1.5 transition-colors ${
                          isPrivateRepo
                            ? 'bg-indigo-500/15 border-indigo-500/40 text-indigo-300'
                            : 'bg-slate-800 border-slate-700 text-slate-300 hover:bg-slate-750'
                        }`}
                      >
                        {isPrivateRepo ? <Lock className="w-3.5 h-3.5" /> : <Unlock className="w-3.5 h-3.5" />}
                        {isPrivateRepo ? 'Private' : 'Public'}
                      </button>
                    </div>
                    <p className="text-xs text-slate-500">
                      Automatically prepares `.gitignore`, Prisma build scripts, `force-dynamic` API routes, and pushes to `main`.
                    </p>
                  </div>

                  {/* 2. Database Provisioning */}
                  {preflight.hasPrisma && (
                    <div className="p-4 rounded-xl bg-slate-800/40 border border-slate-700/70 space-y-3">
                      <div className="flex items-center justify-between">
                        <label className="text-sm font-medium text-white flex items-center gap-2">
                          <Database className="w-4 h-4 text-emerald-400" />
                          PostgreSQL Database (Prisma Detected)
                        </label>
                        {preflight.existingState?.neonProjectId && (
                          <span className="text-[11px] px-2 py-0.5 rounded bg-emerald-500/15 border border-emerald-500/30 text-emerald-300 font-mono">
                            Reusing Neon: {preflight.existingState.neonProjectId}
                          </span>
                        )}
                      </div>

                      <div className={`grid gap-2 ${isVmVps ? 'grid-cols-2 sm:grid-cols-4' : 'grid-cols-3'}`}>
                        {[
                          ...(isVmVps
                            ? [{ id: 'local_docker', title: 'Local Postgres', desc: 'Docker DB (€0)' }]
                            : []),
                          { id: 'neon', title: 'Auto Neon DB', desc: 'Serverless Postgres' },
                          { id: 'custom_url', title: 'Custom URL', desc: 'Bring your own DB' },
                          { id: 'skip', title: 'Skip DB', desc: 'Configure later' }
                        ].map((opt) => (
                          <div
                            key={opt.id}
                            onClick={() => setDbMode(opt.id)}
                            className={`p-3 rounded-lg border text-left transition-all cursor-pointer ${
                              dbMode === opt.id
                                ? 'bg-indigo-500/15 border-indigo-400/60 text-white'
                                : 'bg-slate-900/60 border-slate-800 text-slate-400 hover:border-slate-700'
                            }`}
                          >
                            <div className="flex items-start justify-between gap-1">
                              <span className="text-xs font-semibold">{opt.title}</span>
                              <button
                                type="button"
                                onClick={(e) => {
                                  e.stopPropagation();
                                  setOpenDbInfo((cur) => (cur === opt.id ? null : opt.id));
                                }}
                                aria-label={`Info about ${opt.title}`}
                                className="p-0.5 text-slate-500 hover:text-slate-200"
                              >
                                <Info className="w-3 h-3" />
                              </button>
                            </div>
                            <div className="text-[11px] opacity-75 mt-0.5">{opt.desc}</div>
                          </div>
                        ))}
                      </div>
                      {openDbInfo && DB_MODE_INFO[openDbInfo] && (
                        <p className="text-[11px] text-slate-300 bg-slate-900/70 border border-slate-700/80 rounded-lg px-3 py-2">
                          {DB_MODE_INFO[openDbInfo]}
                        </p>
                      )}

                      {dbMode === 'neon' && (
                        <div className="space-y-2 pt-1">
                          {!preflight.hasNeonToken ? (
                            <div className="space-y-2">
                              <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-amber-300 bg-amber-500/10 border border-amber-500/20 rounded-lg px-3 py-2">
                                <span>
                                  Neon API Key is not configured yet. Add it in Settings or switch to Custom PostgreSQL URL.
                                </span>
                                <button
                                  type="button"
                                  onClick={() => setOpenTokenGuide((prev) => (prev === 'neon-token' ? null : 'neon-token'))}
                                  className="inline-flex items-center gap-1 text-indigo-300 hover:text-indigo-200 font-medium shrink-0"
                                >
                                  <HelpCircle className="w-3.5 h-3.5" />
                                  How to do this?
                                  {openTokenGuide === 'neon-token' ? (
                                    <ChevronUp className="w-3 h-3" />
                                  ) : (
                                    <ChevronDown className="w-3 h-3" />
                                  )}
                                </button>
                              </div>
                              {openTokenGuide === 'neon-token' && TOKEN_GUIDES['neon-token'] && (
                                <div className="rounded-lg bg-slate-900/80 border border-indigo-500/25 p-3 space-y-2 text-xs">
                                  <p className="text-slate-200 leading-relaxed">{TOKEN_GUIDES['neon-token'].summary}</p>
                                  <ol className="list-decimal list-inside space-y-1 text-slate-400">
                                    {TOKEN_GUIDES['neon-token'].steps.map((step, idx) => (
                                      <li key={idx} className="leading-relaxed">{step}</li>
                                    ))}
                                  </ol>
                                  <button
                                    type="button"
                                    onClick={() => openExternal(TOKEN_GUIDES['neon-token'].url)}
                                    className="inline-flex items-center gap-1.5 text-indigo-400 hover:text-indigo-300 font-medium pt-0.5"
                                  >
                                    <ExternalLink className="w-3 h-3" />
                                    {TOKEN_GUIDES['neon-token'].linkLabel}
                                  </button>
                                </div>
                              )}
                            </div>
                          ) : (
                            <div>
                              <label className="text-xs text-slate-400 block mb-1">Neon Region</label>
                              <select
                                value={neonRegion}
                                onChange={(e) => setNeonRegion(e.target.value)}
                                className="input w-full text-xs"
                              >
                                {NEON_REGIONS.map((r) => (
                                  <option key={r.id} value={r.id}>
                                    {r.label}
                                  </option>
                                ))}
                              </select>
                            </div>
                          )}
                        </div>
                      )}

                      {dbMode === 'custom_url' && (
                        <div className="pt-1">
                          <label className="text-xs text-slate-400 block mb-1">PostgreSQL Connection URI</label>
                          <input
                            type="password"
                            value={customDatabaseUrl}
                            onChange={(e) => setCustomDatabaseUrl(e.target.value)}
                            placeholder="postgresql://user:password@host/dbname?sslmode=require"
                            className="input w-full font-mono text-xs"
                          />
                        </div>
                      )}

                      {dbMode === 'skip' && preflight.hasPrisma && (
                        <p className="text-xs text-amber-300 bg-amber-500/10 border border-amber-500/20 rounded-lg px-3 py-2">
                          This app uses Prisma — routes that query the database require <code className="text-amber-200">DATABASE_URL</code> configured on your hosting provider, otherwise server pages may return 500 errors.
                        </p>
                      )}

                      {dbMode !== 'skip' && (
                        <div className="space-y-2.5 pt-1 border-t border-slate-700/60">
                          <label className="flex items-center gap-2 text-xs text-slate-300 cursor-pointer pt-1">
                            <input
                              type="checkbox"
                              checked={runPrismaPush}
                              onChange={(e) => setRunPrismaPush(e.target.checked)}
                              className="rounded border-slate-600 bg-slate-900 text-indigo-500 focus:ring-indigo-500"
                            />
                            Sync Prisma schema automatically ({preflight.hasPrismaMigrations ? (
                              <code className="text-emerald-300">prisma migrate deploy</code>
                            ) : (
                              <code className="text-emerald-300">prisma db push</code>
                            )})
                          </label>

                          {runPrismaPush && (
                            <>
                              <p className="text-[11px] text-slate-400">
                                {preflight.hasPrismaMigrations
                                  ? 'Migrations detected in prisma/migrations — running safe prisma migrate deploy.'
                                  : dbMode === 'neon' && !preflight.existingState?.neonProjectId
                                  ? 'Fresh Neon database — initial prisma db push runs cleanly and directUrl is injected automatically.'
                                  : 'Safe mode enabled — runs prisma db push without --accept-data-loss on existing databases unless checked below.'}
                              </p>

                              {!preflight.hasPrismaMigrations && (
                                <label className="flex items-center gap-2 text-[11px] text-amber-300/90 cursor-pointer">
                                  <input
                                    type="checkbox"
                                    checked={allowDestructivePush}
                                    onChange={(e) => setAllowDestructivePush(e.target.checked)}
                                    className="rounded border-amber-500/40 bg-slate-900 text-amber-500 focus:ring-amber-500"
                                  />
                                  Allow destructive schema push (<code className="text-amber-200">--accept-data-loss</code>)
                                </label>
                              )}

                              <div className="pt-1">
                                <button
                                  type="button"
                                  onClick={() => setShowAdminBootstrap((v) => !v)}
                                  className="text-xs text-indigo-400 hover:text-indigo-300 inline-flex items-center gap-1"
                                >
                                  {showAdminBootstrap ? <ChevronUp className="w-3.5 h-3.5" /> : <ChevronDown className="w-3.5 h-3.5" />}
                                  {showAdminBootstrap ? 'Hide Production Super-Admin Bootstrap' : 'Optional: Bootstrap Production Super-Admin'}
                                </button>

                                {showAdminBootstrap && (
                                  <div className="mt-2 p-3 rounded-lg bg-slate-900/60 border border-slate-700/70 space-y-2">
                                    <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                                      <input
                                        type="email"
                                        value={bootstrapAdminEmail}
                                        onChange={(e) => setBootstrapAdminEmail(e.target.value)}
                                        placeholder="admin@yourdomain.com"
                                        className="input w-full font-mono text-xs"
                                      />
                                      <input
                                        type="password"
                                        value={bootstrapAdminPassword}
                                        onChange={(e) => setBootstrapAdminPassword(e.target.value)}
                                        placeholder="Password (min 8 chars)"
                                        className="input w-full font-mono text-xs"
                                      />
                                    </div>
                                    <p className="text-[11px] text-slate-500">
                                      Creates or promotes one <code className="text-slate-300">SUPER_ADMIN</code> user in production via env vars (never saved to Git or disk).
                                    </p>
                                  </div>
                                )}
                              </div>
                            </>
                          )}
                        </div>
                      )}
                    </div>
                  )}

                  {/* 3. Environment Variables */}
                  <div className="p-4 rounded-xl bg-slate-800/40 border border-slate-700/70 space-y-2.5">
                    <div className="flex items-center justify-between">
                      <span className="text-sm font-medium text-white flex items-center gap-2">
                        <KeyRound className="w-4 h-4 text-indigo-400" />
                        Vercel Environment Variables
                      </span>
                      <label className="flex items-center gap-2 text-xs text-slate-300 cursor-pointer">
                        <input
                          type="checkbox"
                          checked={syncLocalEnvKeys}
                          onChange={(e) => setSyncLocalEnvKeys(e.target.checked)}
                          className="rounded border-slate-600 bg-slate-900 text-indigo-500"
                        />
                        Sync local `.env.local` keys
                      </label>
                    </div>
                    <p className="text-xs text-slate-400">
                      <code className="text-indigo-300">DATABASE_URL</code>,{' '}
                      <code className="text-indigo-300">DIRECT_URL</code>,{' '}
                      <code className="text-indigo-300">NEXTAUTH_SECRET</code>, and{' '}
                      <code className="text-indigo-300">NEXTAUTH_URL</code> are automatically injected and encrypted on Vercel.
                    </p>
                    {syncLocalEnvKeys && preflight.detectedEnvKeys?.length > 0 && (
                      <div className="flex flex-wrap gap-1.5 pt-1">
                        {preflight.detectedEnvKeys.map((k) => (
                          <span
                            key={k}
                            className="px-2 py-0.5 rounded bg-slate-900 border border-slate-700 font-mono text-[11px] text-slate-300"
                          >
                            {k}
                          </span>
                        ))}
                      </div>
                    )}

                    {/* Zero-Config Redis / Upstash Cache ENV */}
                    {preflight.cacheSummary && (
                      <div className="pt-2 border-t border-slate-700/60 space-y-2">
                        <div className="flex items-center justify-between gap-2 flex-wrap">
                          <div className="flex items-center gap-2">
                            <span className="text-xs font-medium text-slate-300">Cache Driver:</span>
                            <span
                              className={`px-2 py-0.5 rounded-full text-[11px] font-medium border ${
                                preflight.cacheSummary.detectedProvider !== 'memory' ||
                                (upstashUrl.trim() && upstashToken.trim()) ||
                                redisUrl.trim()
                                  ? 'bg-emerald-500/15 border-emerald-500/30 text-emerald-300'
                                  : 'bg-slate-900 border-slate-700 text-slate-400'
                              }`}
                            >
                              {upstashUrl.trim() && upstashToken.trim()
                                ? 'Upstash Redis REST (Custom ENV)'
                                : redisUrl.trim()
                                ? 'TCP Redis (Custom ENV)'
                                : preflight.cacheSummary.detectedProvider === 'upstash'
                                ? 'Upstash Redis REST (.env.local)'
                                : preflight.cacheSummary.detectedProvider === 'redis'
                                ? 'TCP Redis (.env.local)'
                                : 'In-Memory LRU Fallback'}
                            </span>
                          </div>
                          <button
                            type="button"
                            onClick={() => setShowCacheEnv((v) => !v)}
                            className="text-xs text-indigo-400 hover:text-indigo-300 inline-flex items-center gap-1"
                          >
                            {showCacheEnv ? <ChevronUp className="w-3.5 h-3.5" /> : <ChevronDown className="w-3.5 h-3.5" />}
                            {showCacheEnv ? 'Hide Redis ENV' : 'Add Redis / Upstash ENV'}
                          </button>
                        </div>

                        {showCacheEnv && (
                          <div className="space-y-2 pt-1">
                            <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                              <input
                                type="text"
                                value={upstashUrl}
                                onChange={(e) => setUpstashUrl(e.target.value)}
                                placeholder="UPSTASH_REDIS_REST_URL (https://...)"
                                className="input w-full font-mono text-xs"
                              />
                              <input
                                type="password"
                                value={upstashToken}
                                onChange={(e) => setUpstashToken(e.target.value)}
                                placeholder="UPSTASH_REDIS_REST_TOKEN"
                                className="input w-full font-mono text-xs"
                              />
                            </div>
                            <input
                              type="password"
                              value={redisUrl}
                              onChange={(e) => setRedisUrl(e.target.value)}
                              placeholder="Or standard REDIS_URL (redis://default:pass@host:6379)"
                              className="input w-full font-mono text-xs"
                            />
                            <p className="text-[11px] text-slate-500">
                              Plug-and-play: <code className="text-slate-300">src/lib/cache.ts</code> switches automatically from In-Memory to Redis/Upstash with zero code changes.
                            </p>
                          </div>
                        )}
                      </div>
                    )}

                    {/* Optional Vercel Blob Token */}
                    <div className="pt-2 border-t border-slate-700/60 space-y-1.5">
                      <label className="text-xs font-medium text-slate-300 block">
                        Vercel Blob Token <span className="font-normal text-slate-500">(Optional — BLOB_READ_WRITE_TOKEN)</span>
                      </label>
                      <input
                        type="password"
                        value={blobReadWriteToken}
                        onChange={(e) => setBlobReadWriteToken(e.target.value)}
                        placeholder="vercel_blob_rw_..."
                        className="input w-full font-mono text-xs"
                      />
                    </div>

                    {/* OAuth & Auth Setup (Google / GitHub) + Copy-Paste Callbacks & Guide */}
                    <div className="pt-2 border-t border-slate-700/60 space-y-2.5">
                      <div className="flex items-center justify-between gap-2 flex-wrap">
                        <span className="text-xs font-medium text-slate-300">
                          OAuth Sign-In <span className="font-normal text-slate-500">(Google / GitHub)</span>
                        </span>
                        <button
                          type="button"
                          onClick={() => setShowAuthSetup((v) => !v)}
                          className="text-xs text-indigo-400 hover:text-indigo-300 inline-flex items-center gap-1"
                        >
                          {showAuthSetup ? <ChevronUp className="w-3.5 h-3.5" /> : <ChevronDown className="w-3.5 h-3.5" />}
                          {showAuthSetup ? 'Hide Auth Setup' : 'Configure Google / GitHub OAuth'}
                        </button>
                      </div>

                      {showAuthSetup && (() => {
                        const cleanDom = customDomain.trim().replace(/^https?:\/\//i, '').replace(/\/+$/, '');
                        const prodOrigin = cleanDom
                          ? `https://${cleanDom}`
                          : `https://${(repoName || 'your-app').trim()}.vercel.app`;
                        const localGoogleCb = 'http://localhost:3000/api/auth/callback/google';
                        const prodGoogleCb = `${prodOrigin}/api/auth/callback/google`;
                        const localGithubCb = 'http://localhost:3000/api/auth/callback/github';
                        const prodGithubCb = `${prodOrigin}/api/auth/callback/github`;

                        return (
                          <div className="p-3 rounded-lg bg-slate-900/65 border border-slate-700/70 space-y-3 text-xs">
                            {/* Copy-paste callback URLs */}
                            <div className="space-y-1.5">
                              <p className="text-[11px] font-semibold text-indigo-300">
                                Copy-Paste Callback URLs (Redirect URIs)
                              </p>
                              {[
                                { key: 'g-local', label: 'Google (Local)', val: localGoogleCb },
                                { key: 'g-prod', label: 'Google (Prod)', val: prodGoogleCb },
                                { key: 'gh-local', label: 'GitHub (Local)', val: localGithubCb },
                                { key: 'gh-prod', label: 'GitHub (Prod)', val: prodGithubCb }
                              ].map((item) => (
                                <div key={item.key} className="flex items-center justify-between gap-2 bg-slate-950/70 border border-slate-800 rounded px-2 py-1">
                                  <span className="text-[10px] text-slate-400 shrink-0 w-24">{item.label}</span>
                                  <code className="text-[10px] text-emerald-300 truncate flex-1">{item.val}</code>
                                  <button
                                    type="button"
                                    onClick={() => handleCopy(item.val, item.key)}
                                    className="p-1 rounded hover:bg-slate-800 text-slate-300 shrink-0"
                                    title="Copy URL"
                                  >
                                    {copiedKey === item.key ? (
                                      <Check className="w-3 h-3 text-emerald-400" />
                                    ) : (
                                      <Copy className="w-3 h-3" />
                                    )}
                                  </button>
                                </div>
                              ))}
                            </div>

                            {/* Google Keys */}
                            <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                              <input
                                type="text"
                                value={googleClientId}
                                onChange={(e) => setGoogleClientId(e.target.value)}
                                placeholder="GOOGLE_CLIENT_ID"
                                className="input w-full font-mono text-xs"
                              />
                              <input
                                type="password"
                                value={googleClientSecret}
                                onChange={(e) => setGoogleClientSecret(e.target.value)}
                                placeholder="GOOGLE_CLIENT_SECRET"
                                className="input w-full font-mono text-xs"
                              />
                            </div>

                            {/* GitHub Keys */}
                            <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                              <input
                                type="text"
                                value={githubClientId}
                                onChange={(e) => setGithubClientId(e.target.value)}
                                placeholder="GITHUB_ID (OAuth Client ID)"
                                className="input w-full font-mono text-xs"
                              />
                              <input
                                type="password"
                                value={githubClientSecret}
                                onChange={(e) => setGithubClientSecret(e.target.value)}
                                placeholder="GITHUB_SECRET"
                                className="input w-full font-mono text-xs"
                              />
                            </div>

                            {/* Built-in step-by-step guide */}
                            <div className="p-2.5 rounded bg-slate-950/60 border border-slate-800 text-[11px] text-slate-400 space-y-1.5 leading-relaxed">
                              <p className="font-semibold text-slate-200">Quick Setup Guide</p>
                              <p>
                                <strong className="text-slate-300">Google:</strong> Open Google Cloud Console → APIs &amp; Services → OAuth consent screen → Credentials → Create OAuth client ID (Web application). Add <code className="text-indigo-300">http://localhost:3000</code> and <code className="text-indigo-300">{prodOrigin}</code> to Authorized Origins, and paste the two Google Redirect URIs above.
                              </p>
                              <p>
                                <strong className="text-slate-300">GitHub:</strong> Open GitHub → Settings → Developer settings → OAuth Apps → New OAuth App. Set Homepage URL to <code className="text-indigo-300">{prodOrigin}</code> and Authorization callback URL to the GitHub Callback URL above.
                              </p>
                              <p className="text-slate-500">
                                Note: Email/password (Credentials) works automatically out of the box using PostgreSQL + NEXTAUTH_SECRET. Any OAuth keys entered here are encrypted and pushed to Vercel automatically.
                              </p>
                            </div>
                          </div>
                        );
                      })()}
                    </div>
                  </div>

                  {/* 4. Custom Domain & Optional Cloudflare Auto-DNS */}
                  <div className="p-4 rounded-xl bg-slate-800/40 border border-slate-700/70 space-y-3">
                    <label className="text-sm font-medium text-white flex items-center gap-2">
                      <Globe className="w-4 h-4 text-sky-400" />
                      Custom Domain <span className="text-xs font-normal text-slate-500">(Optional)</span>
                    </label>
                    <input
                      type="text"
                      value={customDomain}
                      onChange={(e) => setCustomDomain(e.target.value)}
                      placeholder="app.yourdomain.com or yourdomain.com"
                      className="input w-full font-mono text-sm"
                    />
                    <div className="flex items-center justify-between gap-2 flex-wrap">
                      <label
                        className={`flex items-center gap-2 text-xs ${
                          preflight.hasCloudflareToken && customDomain.trim()
                            ? 'text-slate-300 cursor-pointer'
                            : 'text-slate-500 cursor-not-allowed'
                        }`}
                      >
                        <input
                          type="checkbox"
                          disabled={!preflight.hasCloudflareToken || !customDomain.trim()}
                          checked={autoCloudflareDns}
                          onChange={(e) => setAutoCloudflareDns(e.target.checked)}
                          className="rounded border-slate-600 bg-slate-900 text-sky-500"
                        />
                        <Cloud className="w-3.5 h-3.5 text-sky-400" />
                        Auto-configure DNS via Cloudflare
                      </label>
                      {preflight.existingState?.customDomain && (
                        <button
                          type="button"
                          onClick={() => handleVerifyDomain(preflight.existingState.customDomain)}
                          disabled={isVerifyingDomain}
                          className="text-xs text-indigo-400 hover:text-indigo-300 inline-flex items-center gap-1"
                        >
                          <RefreshCw className={`w-3 h-3 ${isVerifyingDomain ? 'animate-spin' : ''}`} />
                          Re-check Existing Domain
                        </button>
                      )}
                    </div>
                    <label
                      className={`flex items-center gap-2 text-xs ${
                        customDomain.trim()
                          ? 'text-slate-300 cursor-pointer'
                          : 'text-slate-500 cursor-not-allowed'
                      }`}
                    >
                      <input
                        type="checkbox"
                        disabled={!customDomain.trim()}
                        checked={attachWildcardSubdomain}
                        onChange={(e) => setAttachWildcardSubdomain(e.target.checked)}
                        className="rounded border-slate-600 bg-slate-900 text-indigo-500"
                      />
                      Also attach wildcard subdomain (<code className="text-indigo-300">*.{customDomain.trim() || 'domain.com'}</code>) &amp; set <code className="text-indigo-300">ENABLE_SUBDOMAINS=true</code>
                    </label>
                    {domainVerifyInfo && (
                      <div
                        className={`p-2.5 rounded-lg text-xs border ${
                          domainVerifyInfo.verified && !domainVerifyInfo.misconfigured
                            ? 'bg-emerald-500/10 border-emerald-500/30 text-emerald-300'
                            : 'bg-amber-500/10 border-amber-500/30 text-amber-300'
                        }`}
                      >
                        {domainVerifyInfo.message}
                      </div>
                    )}
                  </div>

                  {/* Advanced (Vercel Team ID) */}
                  <div>
                    <button
                      type="button"
                      onClick={() => setShowAdvanced((v) => !v)}
                      className="text-xs text-slate-400 hover:text-slate-200 inline-flex items-center gap-1"
                    >
                      {showAdvanced ? <ChevronUp className="w-3.5 h-3.5" /> : <ChevronDown className="w-3.5 h-3.5" />}
                      Advanced Options (Vercel Team ID)
                    </button>
                    {showAdvanced && (
                      <div className="mt-2">
                        <input
                          type="text"
                          value={vercelTeamId}
                          onChange={(e) => setVercelTeamId(e.target.value)}
                          placeholder="team_xxxxxxxxxxxx (leave blank for personal account)"
                          className="input w-full font-mono text-xs"
                        />
                      </div>
                    )}
                  </div>
                </div>
              )}
            </>
          )}
        </div>

        {/* Footer */}
        <div className="flex items-center justify-between px-6 py-4 border-t border-slate-800 bg-slate-900/90">
          <button
            onClick={onClose}
            disabled={isPublishing}
            className="btn-secondary text-sm disabled:opacity-40"
          >
            {publishResult ? 'Done' : 'Cancel'}
          </button>

          {publishResult ? (
            <button
              onClick={() => setPublishResult(null)}
              className="btn-primary text-sm inline-flex items-center gap-2"
            >
              <RefreshCw className="w-4 h-4" />
              Publish Update / Domain
            </button>
          ) : (
            <button
              onClick={handlePublish}
              disabled={!canStart}
              className="btn-primary text-sm inline-flex items-center gap-2 disabled:opacity-40 disabled:cursor-not-allowed"
            >
              {isPublishing ? (
                <>
                  <Loader2 className="w-4 h-4 animate-spin" />
                  Publishing...
                </>
              ) : (
                <>
                  <Rocket className="w-4 h-4" />
                  {isDesktop
                    ? isDesktopLocal
                      ? 'Build Native Installer'
                      : 'Trigger Cloud Release'
                    : isMobile
                    ? isMobileOta
                      ? 'Publish OTA Update'
                      : isMobileGithubCi
                      ? 'Trigger Mobile CI'
                      : isMobileStore
                      ? 'Start Store Build'
                      : 'Build Preview APK + QR'
                    : preflight?.existingState?.deployUrl
                    ? 'Republish Full-Stack'
                    : 'Publish Full-Stack'}
                </>
              )}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
