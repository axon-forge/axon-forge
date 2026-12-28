/**
 * Collapsible "How to do this?" guides for every hosting/database/CI token in Axon Forge.
 * Each entry has:
 * - summary: short, clear description shown before the steps and link
 * - steps: 3 concise numbered steps
 * - url: direct link to the provider's token/key creation page
 * - linkLabel: button text for the external link
 */
export const TOKEN_GUIDES = {
  'github-token': {
    summary: 'Lets Axon Forge create repositories, push generated code, and trigger release workflows on your GitHub account.',
    steps: [
      'Sign in to GitHub and open Personal Access Tokens (classic) using the link below.',
      'Give the token a name (e.g. "Axon Forge"), keep the repo and workflow scopes checked, and click Generate token.',
      'Copy the generated ghp_... token and paste it into this field, then click Save.',
    ],
    url: 'https://github.com/settings/tokens/new?scopes=repo,workflow&description=Axon%20Forge',
    linkLabel: 'Open GitHub Token Settings',
  },
  'vercel-token': {
    summary: 'Allows Axon Forge to create Vercel projects, sync environment variables, and run production deployments.',
    steps: [
      'Sign in to Vercel and open Account Settings → Tokens using the link below.',
      'Enter a name (e.g. "Axon Forge"), choose your scope and expiration, then click Create Token.',
      'Copy the token immediately (shown only once), paste it here, and click Save.',
    ],
    url: 'https://vercel.com/account/tokens',
    linkLabel: 'Open Vercel Tokens',
  },
  'neon-token': {
    summary: 'Enables 1-click serverless PostgreSQL provisioning under your own Neon account (free tier available, 100% your data).',
    steps: [
      'Open console.neon.tech, click your profile icon (top-right), and go to Account Settings → API Keys.',
      'Click "Create new API key", give it a name (e.g. "Axon Forge"), and copy the generated key.',
      'Paste the key into this field and click Save — the Neon PostgreSQL chip turns green and Auto Neon DB works in 1 click.',
    ],
    url: 'https://console.neon.tech/app/settings/api-keys',
    linkLabel: 'Open Neon API Keys',
  },
  'cloudflare-token': {
    summary: 'Optional token that lets Axon Forge automatically configure A/CNAME DNS records for your custom domain.',
    steps: [
      'Open Cloudflare Profile → API Tokens using the link below and click "Create Token".',
      'Use the "Edit zone DNS" template and select Zone → DNS → Edit for the domain(s) you want to connect.',
      'Create the token, copy it, paste it here, and click Save.',
    ],
    url: 'https://dash.cloudflare.com/profile/api-tokens',
    linkLabel: 'Open Cloudflare API Tokens',
  },
  'hetzner-token': {
    summary: 'Lets Axon Forge spin up an affordable Hetzner VPS with Docker, Caddy auto-HTTPS, and built-in PostgreSQL.',
    steps: [
      'Log in to Hetzner Cloud Console and select (or create) a Project.',
      'Go to Security → API Tokens, click "Generate API Token", and select Read & Write permissions.',
      'Copy the token, paste it here, and click Save.',
    ],
    url: 'https://console.hetzner.cloud/',
    linkLabel: 'Open Hetzner Cloud Console',
  },
  'digitalocean-token': {
    summary: 'Enables 1-click Ubuntu Droplet provisioning on DigitalOcean with Docker, Caddy HTTPS, and built-in PostgreSQL.',
    steps: [
      'Log in to DigitalOcean and open API → Tokens using the link below.',
      'Click "Generate New Token", enter a name, and grant Read & Write scope.',
      'Copy the generated dop_v1_... token, paste it here, and click Save.',
    ],
    url: 'https://cloud.digitalocean.com/account/api/tokens',
    linkLabel: 'Open DigitalOcean API Tokens',
  },
  'coolify-url': {
    summary: 'Base address of your self-hosted Coolify dashboard so Axon Forge knows where to deploy your apps.',
    steps: [
      'Open your running Coolify panel in the browser.',
      'Copy the root URL without a trailing slash (for example: https://coolify.yourdomain.com).',
      'Paste the URL here and click Save, then add your Coolify API Token below.',
    ],
    url: 'https://coolify.io/docs',
    linkLabel: 'Open Coolify Docs',
  },
  'coolify-token': {
    summary: 'Authenticates Axon Forge with your self-hosted Coolify API to create and deploy applications automatically.',
    steps: [
      'Open your Coolify dashboard and go to Keys & Tokens → API Tokens.',
      'Create a new token with full deploy permissions and copy it immediately.',
      'Paste the token here and click Save alongside your Coolify Instance URL.',
    ],
    url: 'https://coolify.io/docs/api-reference/authorization',
    linkLabel: 'Open Coolify API Guide',
  },
  'aws-access-key-id': {
    summary: 'Public identifier of an AWS IAM key with Lightsail permissions for pure-Rust SigV4 VPS deployments.',
    steps: [
      'Open AWS IAM → Security Credentials using the link below (or create a dedicated IAM user with Lightsail access).',
      'Under Access keys, click "Create access key" and select "Command Line Interface" or "Third-party service".',
      'Copy the Access key ID (starts with AKIA...), paste it here, and save your Secret Access Key below.',
    ],
    url: 'https://console.aws.amazon.com/iam/home#/security_credentials',
    linkLabel: 'Open AWS Security Credentials',
  },
  'aws-secret-access-key': {
    summary: 'Secret key paired with your AWS Access Key ID above to sign Lightsail API requests securely.',
    steps: [
      'From the same AWS Access key creation screen where you copied your Access Key ID.',
      'Copy the Secret access key (AWS shows it only once — save a backup or download the CSV).',
      'Paste it into this field and click Save.',
    ],
    url: 'https://console.aws.amazon.com/iam/home#/security_credentials',
    linkLabel: 'Open AWS Security Credentials',
  },
  'vultr-token': {
    summary: 'Allows Axon Forge to deploy Docker + Caddy + built-in PostgreSQL onto a Vultr Cloud VPS in 1 click.',
    steps: [
      'Log in to Vultr and open Account → API using the link below.',
      'Click "Enable API" if needed, then whitelist your current IP (or allow IPv4) and copy the API key.',
      'Paste the API key here and click Save.',
    ],
    url: 'https://my.vultr.com/settings/#settingsapi',
    linkLabel: 'Open Vultr API Settings',
  },
  'fly-token': {
    summary: 'Grants Axon Forge permission to deploy containerized apps and databases onto global Fly.io edge machines.',
    steps: [
      'Sign in to Fly.io and open Account → Tokens using the link below.',
      'Click "Create Access Token", name it "Axon Forge", and copy the generated token.',
      'Paste the token here and click Save.',
    ],
    url: 'https://fly.io/user/personal_access_tokens',
    linkLabel: 'Open Fly.io Tokens',
  },
  'expo-token': {
    summary: 'Used for 1-click Expo EAS Android/iOS preview builds, instant OTA updates, and store submissions.',
    steps: [
      'Sign in to expo.dev and open Account Settings → Access Tokens using the link below.',
      'Click "Create Token", enter a name (e.g. "Axon Forge"), and copy the token.',
      'Paste the token here and click Save.',
    ],
    url: 'https://expo.dev/settings/access-tokens',
    linkLabel: 'Open Expo Access Tokens',
  },
};
