use crate::*;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

// ==================== EXTERNAL VARIANT CACHE (.axvc = Gzip JSON) ====================
// Stored outside client project repositories under %LOCALAPPDATA%/axiom-forge/variant-cache/<project_id>.axvc
// Keeps client projects clean while caching unlimited generated Copy Tones + Color Palettes (~4-8 KB compressed).

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl RgbColor {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub fn to_rgb_space(&self) -> String {
        format!("{} {} {}", self.r, self.g, self.b)
    }

    pub fn to_hex(&self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColorPaletteChord {
    pub id: String,
    pub name: String,
    pub mood: String,
    pub is_dark: bool,
    pub recommended: bool,
    pub wcag_fg_ratio: f64,
    pub wcag_primary_ratio: f64,
    pub background: String,
    pub foreground: String,
    pub surface: String,
    pub primary: String,
    pub primary_foreground: String,
    pub secondary: String,
    pub accent: String,
    pub muted: String,
    pub muted_foreground: String,
    pub border: String,
    pub swatches: Vec<String>,
}

#[derive(Debug, Clone)]
struct PaletteSpec {
    id: &'static str,
    name: &'static str,
    mood: &'static str,
    is_dark: bool,
    background: RgbColor,
    foreground: RgbColor,
    surface: RgbColor,
    primary: RgbColor,
    primary_foreground: RgbColor,
    secondary: RgbColor,
    accent: RgbColor,
    muted: RgbColor,
    muted_foreground: RgbColor,
    border: RgbColor,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyToneProfile {
    pub id: String,
    pub name: String,
    pub tagline: String,
    pub directive: String,
    pub recommended: bool,
    pub cached: bool,
    pub is_active: bool,
    pub slot_count: usize,
    pub source: String, // "original" | "cached" | "idle_cron" | "uncached"
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CachedCopyVariant {
    pub tone_id: String,
    pub source: String, // "original" | "manual" | "idle_cron"
    pub updated_at: String,
    pub slots: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CustomToneMeta {
    pub id: String,
    pub name: String,
    pub tagline: String,
    pub directive: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomCopyQaReply {
    pub assistant_message: String,
    pub ready_to_generate: bool,
    pub suggested_style_name: Option<String>,
    pub synthesized_directive: Option<String>,
    pub model_used: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TypographyPreset {
    pub id: String,
    pub name: String,
    pub tagline: String,
    pub font_heading: String,
    pub font_body: String,
    pub font_mono: String,
    pub heading_tracking: String,
    pub recommended: bool,
    pub is_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DensityPreset {
    pub id: String,
    pub name: String,
    pub tagline: String,
    pub density_scale: String,
    pub card_padding: String,
    pub section_gap: String,
    pub radius_base: String,
    pub recommended: bool,
    pub is_active: bool,
}

fn default_original_variant() -> String {
    "original".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProjectVariantArchive {
    pub schema_version: u32,
    pub project_id: String,
    pub storage_mode: String, // "copy_json" | "jsx_slots"
    pub active_palette_id: String,
    #[serde(default = "default_original_variant")]
    pub active_typography_id: String,
    #[serde(default = "default_original_variant")]
    pub active_density_id: String,
    pub original_css: Option<String>,
    pub original_css_path: Option<String>,
    pub active_copy_tone: String,
    pub updated_at: String,
    #[serde(default)]
    pub custom_tones: BTreeMap<String, CustomToneMeta>,
    pub copy_variants: BTreeMap<String, CachedCopyVariant>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectVariantState {
    pub project_id: String,
    pub storage_mode: String,
    pub recommended_tone_id: String,
    pub recommended_palette_id: String,
    pub recommended_typography_id: String,
    pub recommended_density_id: String,
    pub active_copy_tone: String,
    pub active_palette_id: String,
    pub active_typography_id: String,
    pub active_density_id: String,
    pub cache_size_bytes: u64,
    pub cached_tones_count: usize,
    pub copy_tones: Vec<CopyToneProfile>,
    pub color_palettes: Vec<ColorPaletteChord>,
    pub typography_presets: Vec<TypographyPreset>,
    pub density_presets: Vec<DensityPreset>,
    pub can_apply_palette: bool,
    pub custom_qa_eligible: bool,
    pub custom_qa_hint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VariantCacheStats {
    pub total_files: usize,
    pub total_bytes: u64,
    pub max_bytes: u64,
    pub cache_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VariantApplyResult {
    pub success: bool,
    pub kind: String, // "palette" | "copy_tone"
    pub variant_id: String,
    pub label: String,
    pub from_cache: bool,
    pub latency_ms: u64,
    pub updated_files: Vec<String>,
    pub slots_updated: usize,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct CopySlotItem {
    pub key: String,
    pub rel_path: String,
    pub tag: String,
    pub original_text: String,
    pub current_text: String,
}

const MAX_COPY_SLOTS_PER_PROJECT: usize = 60;

// ==================== WCAG 2.1 CONTRAST & CURATED COLOR CHORDS ====================

fn srgb_channel_linear(c: u8) -> f64 {
    let v = (c as f64) / 255.0;
    if v <= 0.03928 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

pub fn relative_luminance(c: &RgbColor) -> f64 {
    0.2126 * srgb_channel_linear(c.r)
        + 0.7152 * srgb_channel_linear(c.g)
        + 0.0722 * srgb_channel_linear(c.b)
}

pub fn wcag_contrast_ratio(a: &RgbColor, b: &RgbColor) -> f64 {
    let l1 = relative_luminance(a);
    let l2 = relative_luminance(b);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    let ratio = (hi + 0.05) / (lo + 0.05);
    (ratio * 100.0).round() / 100.0
}

fn built_in_palettes() -> Vec<PaletteSpec> {
    vec![
        PaletteSpec {
            id: "indigo_executive",
            name: "Indigo Executive",
            mood: "Crisp B2B SaaS & Workspace",
            is_dark: false,
            background: RgbColor::new(248, 250, 252),
            foreground: RgbColor::new(15, 23, 42),
            surface: RgbColor::new(255, 255, 255),
            primary: RgbColor::new(79, 70, 229),
            primary_foreground: RgbColor::new(255, 255, 255),
            secondary: RgbColor::new(71, 85, 105),
            accent: RgbColor::new(14, 165, 233),
            muted: RgbColor::new(241, 245, 249),
            muted_foreground: RgbColor::new(71, 85, 105),
            border: RgbColor::new(226, 232, 240),
        },
        PaletteSpec {
            id: "clinical_emerald",
            name: "Clinical Emerald",
            mood: "HealthTech, Wellness & EdTech",
            is_dark: false,
            background: RgbColor::new(246, 252, 250),
            foreground: RgbColor::new(15, 36, 33),
            surface: RgbColor::new(255, 255, 255),
            primary: RgbColor::new(15, 118, 110),
            primary_foreground: RgbColor::new(255, 255, 255),
            secondary: RgbColor::new(71, 101, 98),
            accent: RgbColor::new(2, 132, 199),
            muted: RgbColor::new(236, 248, 244),
            muted_foreground: RgbColor::new(63, 94, 89),
            border: RgbColor::new(204, 235, 227),
        },
        PaletteSpec {
            id: "editorial_terracotta",
            name: "Warm Editorial",
            mood: "Commerce, Hospitality & Marketplace",
            is_dark: false,
            background: RgbColor::new(252, 249, 245),
            foreground: RgbColor::new(28, 25, 23),
            surface: RgbColor::new(255, 255, 255),
            primary: RgbColor::new(190, 18, 60),
            primary_foreground: RgbColor::new(255, 255, 255),
            secondary: RgbColor::new(120, 113, 108),
            accent: RgbColor::new(217, 119, 6),
            muted: RgbColor::new(245, 240, 234),
            muted_foreground: RgbColor::new(87, 83, 78),
            border: RgbColor::new(231, 225, 217),
        },
        PaletteSpec {
            id: "ocean_trust",
            name: "Ocean Trust",
            mood: "Legal, Enterprise & GovTech",
            is_dark: false,
            background: RgbColor::new(245, 248, 253),
            foreground: RgbColor::new(15, 23, 42),
            surface: RgbColor::new(255, 255, 255),
            primary: RgbColor::new(29, 78, 216),
            primary_foreground: RgbColor::new(255, 255, 255),
            secondary: RgbColor::new(71, 85, 105),
            accent: RgbColor::new(13, 148, 136),
            muted: RgbColor::new(237, 242, 251),
            muted_foreground: RgbColor::new(68, 82, 103),
            border: RgbColor::new(216, 226, 243),
        },
        PaletteSpec {
            id: "midnight_fintech",
            name: "Midnight Ledger",
            mood: "FinTech, Trading & Capital",
            is_dark: true,
            background: RgbColor::new(9, 13, 24),
            foreground: RgbColor::new(241, 245, 249),
            surface: RgbColor::new(17, 24, 39),
            primary: RgbColor::new(16, 185, 129),
            primary_foreground: RgbColor::new(6, 20, 16),
            secondary: RgbColor::new(148, 163, 184),
            accent: RgbColor::new(99, 102, 241),
            muted: RgbColor::new(26, 35, 52),
            muted_foreground: RgbColor::new(148, 163, 184),
            border: RgbColor::new(38, 49, 71),
        },
        PaletteSpec {
            id: "obsidian_amber",
            name: "Obsidian Telemetry",
            mood: "Industrial, Hardware & IoT",
            is_dark: true,
            background: RgbColor::new(10, 14, 22),
            foreground: RgbColor::new(244, 246, 250),
            surface: RgbColor::new(20, 26, 38),
            primary: RgbColor::new(245, 158, 11),
            primary_foreground: RgbColor::new(17, 13, 4),
            secondary: RgbColor::new(148, 163, 184),
            accent: RgbColor::new(34, 211, 238),
            muted: RgbColor::new(28, 36, 52),
            muted_foreground: RgbColor::new(156, 169, 189),
            border: RgbColor::new(43, 53, 74),
        },
        PaletteSpec {
            id: "violet_devtools",
            name: "Cyber Violet",
            mood: "DevTools, Protocol & Security",
            is_dark: true,
            background: RgbColor::new(11, 11, 18),
            foreground: RgbColor::new(244, 244, 248),
            surface: RgbColor::new(21, 21, 33),
            primary: RgbColor::new(167, 139, 250),
            primary_foreground: RgbColor::new(17, 12, 34),
            secondary: RgbColor::new(161, 161, 178),
            accent: RgbColor::new(34, 211, 238),
            muted: RgbColor::new(30, 30, 46),
            muted_foreground: RgbColor::new(164, 164, 184),
            border: RgbColor::new(46, 46, 68),
        },
        PaletteSpec {
            id: "crisp_monochrome",
            name: "Monochrome Studio",
            mood: "Minimal High-Contrast Editorial",
            is_dark: false,
            background: RgbColor::new(255, 255, 255),
            foreground: RgbColor::new(15, 15, 18),
            surface: RgbColor::new(249, 250, 251),
            primary: RgbColor::new(24, 24, 27),
            primary_foreground: RgbColor::new(255, 255, 255),
            secondary: RgbColor::new(82, 82, 91),
            accent: RgbColor::new(37, 99, 235),
            muted: RgbColor::new(244, 244, 245),
            muted_foreground: RgbColor::new(82, 82, 91),
            border: RgbColor::new(228, 228, 231),
        },
    ]
}

// ==================== COPYWRITING TONE PROFILES & RECOMMENDATION ====================

pub struct ToneDefinition {
    pub id: &'static str,
    pub name: &'static str,
    pub tagline: &'static str,
    pub directive: &'static str,
}

pub fn built_in_tones() -> Vec<ToneDefinition> {
    vec![
        ToneDefinition {
            id: "executive_crisp",
            name: "Executive Crisp",
            tagline: "Concise, outcome-driven, metric-focused (Linear / Stripe style)",
            directive: "Write crisp, confident, scannable B2B product copy. Lead with concrete outcomes, cut filler adjectives, keep CTAs 2-4 words, and preserve numbers cleanly.",
        },
        ToneDefinition {
            id: "trust_clarity",
            name: "Trust & Clarity",
            tagline: "Calm, reassuring, compliant, zero jargon (HealthTech / Legal / FinTech)",
            directive: "Write calm, trustworthy, unambiguous copy focused on reliability, human safety, privacy, and clear step-by-step guidance. Avoid hype or slang.",
        },
        ToneDefinition {
            id: "warm_editorial",
            name: "Warm Editorial",
            tagline: "Inviting, story-rich, crafted hospitality & lifestyle voice",
            directive: "Write warm, sensory, human-first editorial copy that paints a vivid picture for guests or shoppers while keeping navigation labels clear and scannable.",
        },
        ToneDefinition {
            id: "bold_conversion",
            name: "Bold Conversion",
            tagline: "Energetic, persuasive, action-oriented product growth copy",
            directive: "Write punchy, high-momentum copy with strong action verbs, clear value contrast, urgency without cheap clickbait, and persuasive microcopy.",
        },
        ToneDefinition {
            id: "conversational_friendly",
            name: "Friendly & Human",
            tagline: "Approachable, everyday language for consumer & community apps",
            directive: "Write warm, natural, everyday conversational copy that feels helpful and approachable like a knowledgeable teammate. Short sentences, active voice.",
        },
        ToneDefinition {
            id: "technical_precision",
            name: "Technical Precision",
            tagline: "Zero-fluff engineering clarity for DevTools, IoT & DeepTech",
            directive: "Write exact, engineering-grade copy using precise terminology, deterministic metrics, and crisp system labels. Eliminate marketing superlatives.",
        },
        ToneDefinition {
            id: "luxury_refined",
            name: "Refined & Minimal",
            tagline: "Understated, architectural, restrained high-craft voice",
            directive: "Write understated, restrained, high-craft copy with minimal words and quiet authority. Every headline should feel deliberate and uncluttered.",
        },
        ToneDefinition {
            id: "neutral_standard",
            name: "Clean Standard / Neutral",
            tagline: "Straightforward, universal, brand-agnostic UI copy (Admin / Internal Tools / Templates)",
            directive: "Write clear, neutral, standard UI copy without heavy branding personality. Keep headings direct, labels familiar and universal, and actions concise and unambiguous.",
        },
    ]
}

pub fn normalize_domain_key(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "ecommerce" | "commerce" | "hospitality" | "marketplace" | "booking" => Some("ecommerce"),
        "fintech" | "finance" | "billing" => Some("fintech"),
        "health" | "healthcare" | "medical" | "clinical" | "edtech" => Some("health"),
        "iot" | "hardware" | "industrial" | "telemetry" | "manufacturing" => Some("iot"),
        "devtools" | "developer" | "security" | "infrastructure" | "ai" => Some("devtools"),
        "editorial" | "media" | "publishing" | "blog" => Some("editorial"),
        "utility" | "internal" | "admin" => Some("utility"),
        "saas" | "b2b" | "workspace" => Some("saas"),
        _ => None,
    }
}

pub fn resolve_project_domain_key(
    proj_dir: Option<&Path>,
    project_name: &str,
    project_description: &str,
    category: &str,
) -> &'static str {
    if let Some(dir) = proj_dir {
        if let Some(intent) = crate::sanitizer::read_service_page_intent(dir) {
            if let Some(norm) = normalize_domain_key(&intent.domain_key) {
                return norm;
            }
        }
    }
    detect_domain_key(project_name, project_description, category)
}

pub fn detect_domain_key(project_name: &str, project_description: &str, category: &str) -> &'static str {
    let title_low = format!("{} {}", project_name, category).to_lowercase();
    let desc_low = project_description.to_lowercase();

    let count_hits = |text: &str, kws: &[&str]| -> usize {
        kws.iter().filter(|kw| text.contains(**kw)).count()
    };

    let buckets: [(&str, &[&str]); 7] = [
        ("ecommerce", &["hospitality", "hotel", "resort", "vacation rental", "reservation", "guest", "housekeeping", "room", "booking", "ecommerce", "e-commerce", "marketplace", "shop", "store", "rental", "travel", "restaurant", "retail", "ota channel"]),
        ("fintech", &["fintech", "finance", "ledger", "invoice", "payment", "crypto", "trading", "bank", "billing", "treasury", "reconciliation"]),
        ("health", &["health", "medical", "clinic", "patient", "patient care", "biotech", "wellness", "edtech", "education", "learning", "course", "school", "iso-13485"]),
        ("iot", &["cryogenic", "cryolab", "substation", "scada", "tunnel", "bore", "sensor", "iot", "robot", "hardware", "telemetry", "fleet", "manufacturing", "oscilloscope"]),
        ("devtools", &["interop", "protocol", "sdk", "devops", "security", "cyber", "compiler", "cloud", "axon-onto", "neuro-symbolic", "observability", "incident"]),
        ("utility", &["internal tool", "backoffice", "back-office", "admin panel", "crud", "inventory", "white-label", "boilerplate", "starter template"]),
        ("editorial", &["magazine", "newsroom", "editorial", "publication", "media hub", "storytelling"]),
    ];

    let mut best_domain: &'static str = "saas";
    let mut best_score: usize = 0;

    for (dom, kws) in buckets {
        // Title + explicit category carry 3x semantic weight over incidental description buzzwords
        let score = count_hits(&title_low, kws) * 3 + count_hits(&desc_low, kws);
        if score > best_score {
            best_score = score;
            best_domain = dom;
        }
    }

    best_domain
}

pub fn copy_tone_for_domain(dom: &str) -> &'static str {
    match dom {
        "iot" | "devtools" => "technical_precision",
        "fintech" | "health" => "trust_clarity",
        "ecommerce" | "editorial" => "warm_editorial",
        "utility" => "neutral_standard",
        _ => "executive_crisp",
    }
}

pub fn recommend_copy_tone_for_project(project_name: &str, project_description: &str, category: &str) -> &'static str {
    copy_tone_for_domain(detect_domain_key(project_name, project_description, category))
}

pub fn palette_for_domain(dom: &str) -> &'static str {
    match dom {
        "iot" => "obsidian_amber",
        "fintech" => "midnight_fintech",
        "devtools" => "violet_devtools",
        "ecommerce" => "editorial_terracotta",
        "health" => "clinical_emerald",
        "editorial" => "crisp_monochrome",
        _ => "indigo_executive",
    }
}

pub fn recommend_palette_for_project(project_name: &str, project_description: &str, category: &str) -> &'static str {
    palette_for_domain(detect_domain_key(project_name, project_description, category))
}

pub fn built_in_typography_presets() -> Vec<TypographyPreset> {
    vec![
        TypographyPreset {
            id: "modern_geometric".to_string(),
            name: "Modern Geometric".to_string(),
            tagline: "Tight SaaS sans headings with legible UI body (Inter / Plus Jakarta Sans stack)".to_string(),
            font_heading: "'Plus Jakarta Sans', 'Inter', system-ui, -apple-system, sans-serif".to_string(),
            font_body: "'Inter', system-ui, -apple-system, 'Segoe UI', sans-serif".to_string(),
            font_mono: "'JetBrains Mono', ui-monospace, SFMono-Regular, monospace".to_string(),
            heading_tracking: "-0.025em".to_string(),
            recommended: false,
            is_active: false,
        },
        TypographyPreset {
            id: "editorial_serif".to_string(),
            name: "Editorial Serif".to_string(),
            tagline: "Warm magazine headings paired with clean human-readable body text".to_string(),
            font_heading: "'Fraunces', 'Georgia', 'Times New Roman', serif".to_string(),
            font_body: "'Inter', system-ui, -apple-system, sans-serif".to_string(),
            font_mono: "'JetBrains Mono', ui-monospace, monospace".to_string(),
            heading_tracking: "-0.02em".to_string(),
            recommended: false,
            is_active: false,
        },
        TypographyPreset {
            id: "technical_mono".to_string(),
            name: "Technical Mono".to_string(),
            tagline: "Engineering console precision with tabular monospace metrics".to_string(),
            font_heading: "'Space Grotesk', 'Inter', system-ui, sans-serif".to_string(),
            font_body: "'Inter', system-ui, sans-serif".to_string(),
            font_mono: "'JetBrains Mono', 'Fira Code', ui-monospace, monospace".to_string(),
            heading_tracking: "-0.03em".to_string(),
            recommended: false,
            is_active: false,
        },
        TypographyPreset {
            id: "clean_clinical".to_string(),
            name: "Clean Clinical".to_string(),
            tagline: "Open, relaxed character spacing optimized for forms, clinics & compliance".to_string(),
            font_heading: "'DM Sans', 'Inter', system-ui, sans-serif".to_string(),
            font_body: "'Inter', 'Segoe UI', system-ui, sans-serif".to_string(),
            font_mono: "'IBM Plex Mono', ui-monospace, monospace".to_string(),
            heading_tracking: "-0.01em".to_string(),
            recommended: false,
            is_active: false,
        },
        TypographyPreset {
            id: "luxury_display".to_string(),
            name: "Luxury Display".to_string(),
            tagline: "High-contrast serif titles with airy upscale hierarchy".to_string(),
            font_heading: "'Playfair Display', 'Georgia', serif".to_string(),
            font_body: "'Plus Jakarta Sans', 'Inter', system-ui, sans-serif".to_string(),
            font_mono: "'JetBrains Mono', ui-monospace, monospace".to_string(),
            heading_tracking: "-0.015em".to_string(),
            recommended: false,
            is_active: false,
        },
    ]
}

pub fn typography_for_domain(dom: &str) -> &'static str {
    match dom {
        "iot" | "devtools" => "technical_mono",
        "health" | "fintech" => "clean_clinical",
        "ecommerce" | "editorial" => "editorial_serif",
        _ => "modern_geometric",
    }
}

pub fn recommend_typography_for_project(project_name: &str, project_description: &str, category: &str) -> &'static str {
    typography_for_domain(detect_domain_key(project_name, project_description, category))
}

pub fn built_in_density_presets() -> Vec<DensityPreset> {
    vec![
        DensityPreset {
            id: "compact".to_string(),
            name: "Compact Console".to_string(),
            tagline: "High information density for data tables, telemetry & power users".to_string(),
            density_scale: "0.88".to_string(),
            card_padding: "1rem".to_string(),
            section_gap: "1rem".to_string(),
            radius_base: "0.5rem".to_string(),
            recommended: false,
            is_active: false,
        },
        DensityPreset {
            id: "balanced".to_string(),
            name: "Balanced Standard".to_string(),
            tagline: "Clean everyday rhythm across dashboards, modals & landing sections".to_string(),
            density_scale: "1.0".to_string(),
            card_padding: "1.5rem".to_string(),
            section_gap: "1.75rem".to_string(),
            radius_base: "0.75rem".to_string(),
            recommended: false,
            is_active: false,
        },
        DensityPreset {
            id: "spacious".to_string(),
            name: "Spacious Editorial".to_string(),
            tagline: "Generous whitespace & soft corners for commerce, booking & showcase pages".to_string(),
            density_scale: "1.14".to_string(),
            card_padding: "2rem".to_string(),
            section_gap: "2.5rem".to_string(),
            radius_base: "1.125rem".to_string(),
            recommended: false,
            is_active: false,
        },
    ]
}

pub fn density_for_domain(dom: &str) -> &'static str {
    match dom {
        "iot" | "devtools" | "utility" => "compact",
        "ecommerce" | "editorial" => "spacious",
        _ => "balanced",
    }
}

pub fn recommend_density_for_project(project_name: &str, project_description: &str, category: &str) -> &'static str {
    density_for_domain(detect_domain_key(project_name, project_description, category))
}

pub fn format_copywriting_tone_prompt_for_domain(dom: &str) -> String {
    let tone_id = copy_tone_for_domain(dom);
    let tone = built_in_tones()
        .into_iter()
        .find(|t| t.id == tone_id)
        .unwrap_or_else(|| built_in_tones().into_iter().next().unwrap());

    let extra_rule = if tone.id == "neutral_standard" {
        "Keep copy straightforward, neutral, and universal — clear standard UI labels fit best here, avoiding both forced hype and meaningless placeholders (`Lorem ipsum`, `TBD`, `Item 1`)."
    } else {
        "NEVER use lazy placeholder/cliche text like \"Lorem ipsum\", \"TBD\", or generic \"Welcome to our platform\" filler; make headings and CTAs authentic to this domain."
    };

    format!(
        "DOMAIN COPYWRITING VOICE ({} — {}):\n\
         - Tone Directive: {}\n\
         - {}\n\n",
        tone.name, tone.tagline, tone.directive, extra_rule
    )
}

pub fn format_copywriting_tone_prompt(project_name: &str, project_description: &str, category: &str) -> String {
    format_copywriting_tone_prompt_for_domain(detect_domain_key(project_name, project_description, category))
}

// ==================== STORAGE PATHS & GZIP ARCHIVE I/O ====================

pub fn get_variant_cache_dir() -> PathBuf {
    crate::project::get_base_dir().join("variant-cache")
}

fn sanitize_project_id_for_filename(project_id: &str) -> String {
    project_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub fn get_archive_path(project_id: &str) -> PathBuf {
    get_variant_cache_dir().join(format!("{}.axvc", sanitize_project_id_for_filename(project_id)))
}

pub fn load_project_archive(project_id: &str) -> Option<ProjectVariantArchive> {
    let path = get_archive_path(project_id);
    if !path.is_file() {
        return None;
    }
    let bytes = fs::read(&path).ok()?;
    let mut decoder = GzDecoder::new(&bytes[..]);
    let mut json_str = String::new();
    decoder.read_to_string(&mut json_str).ok()?;
    serde_json::from_str(&json_str).ok()
}

pub fn save_project_archive(archive: &ProjectVariantArchive) -> Result<u64, String> {
    let dir = get_variant_cache_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Failed to create variant-cache dir: {}", e))?;
    let path = get_archive_path(&archive.project_id);
    let json_bytes = serde_json::to_vec(archive).map_err(|e| format!("Serialize archive failed: {}", e))?;

    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(&json_bytes)
        .map_err(|e| format!("Gzip compress failed: {}", e))?;
    let compressed = encoder
        .finish()
        .map_err(|e| format!("Gzip finish failed: {}", e))?;

    // Atomic write via tmp + rename
    let tmp_path = dir.join(format!("{}.axvc.tmp", sanitize_project_id_for_filename(&archive.project_id)));
    fs::write(&tmp_path, &compressed).map_err(|e| format!("Write variant cache failed: {}", e))?;
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
    fs::rename(&tmp_path, &path).map_err(|e| format!("Rename variant cache failed: {}", e))?;

    let max_mb = crate::project::get_axiom_settings()
        .get("variantCacheMaxMb")
        .and_then(|v| v.as_u64())
        .unwrap_or(50)
        .clamp(10, 500);
    let _ = enforce_cache_quota(&dir, max_mb * 1024 * 1024, Some(&path));
    Ok(compressed.len() as u64)
}

pub fn enforce_cache_quota(dir: &Path, max_bytes: u64, keep_path: Option<&Path>) -> Result<(), String> {
    if !dir.is_dir() {
        return Ok(());
    }
    let mut entries: Vec<(PathBuf, u64, std::time::SystemTime)> = Vec::new();
    let mut total: u64 = 0;

    for ent in fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
        let p = ent.path();
        if p.extension().and_then(|s| s.to_str()) != Some("axvc") {
            continue;
        }
        if let Ok(meta) = ent.metadata() {
            let sz = meta.len();
            let modified = meta.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH);
            total = total.saturating_add(sz);
            entries.push((p, sz, modified));
        }
    }

    if total <= max_bytes {
        return Ok(());
    }

    // Oldest modified first (LRU eviction)
    entries.sort_by_key(|(_, _, t)| *t);
    for (p, sz, _) in entries {
        if total <= max_bytes {
            break;
        }
        if let Some(kp) = keep_path {
            if p == kp {
                continue;
            }
        }
        if fs::remove_file(&p).is_ok() {
            total = total.saturating_sub(sz);
        }
    }
    Ok(())
}

// ==================== PROJECT METADATA & CSS / THEME DETECTION ====================

fn load_project_meta(project_id: &str) -> (PathBuf, String, String, String) {
    let proj_dir = crate::project::get_project_path(project_id);
    let mut name = project_id.to_string();
    let mut desc = String::new();
    let mut category = String::new();

    if let Ok(all) = crate::project::project_get_all() {
        if let Some(found) = all.into_iter().find(|p| p.get("id").and_then(|v| v.as_str()) == Some(project_id)) {
            if let Some(n) = found.get("name").and_then(|v| v.as_str()) {
                if !n.trim().is_empty() {
                    name = n.to_string();
                }
            }
            if let Some(d) = found.get("description").and_then(|v| v.as_str()) {
                desc = d.to_string();
            }
            if let Some(c) = found.get("category").and_then(|v| v.as_str()) {
                category = c.to_string();
            }
        }
    }

    let cp_path = proj_dir.join(".axiom").join("generation_state.json");
    if let Ok(s) = fs::read_to_string(&cp_path) {
        if let Ok(v) = serde_json::from_str::<Value>(&s) {
            if let Some(n) = v.get("name").and_then(|x| x.as_str()) {
                if !n.trim().is_empty() {
                    name = n.to_string();
                }
            }
            if desc.is_empty() {
                if let Some(d) = v.get("projectDescription").and_then(|x| x.as_str()) {
                    desc = d.to_string();
                }
            }
        }
    }

    let lbg_path = proj_dir.join(".axiom").join("live_builder_guide.json");
    if category.is_empty() {
        if let Ok(s) = fs::read_to_string(&lbg_path) {
            if let Ok(v) = serde_json::from_str::<Value>(&s) {
                if let Some(c) = v
                    .get("projectSpecification")
                    .and_then(|s| s.get("category"))
                    .and_then(|x| x.as_str())
                {
                    category = c.to_string();
                }
            }
        }
    }

    (proj_dir, name, desc, category)
}

fn find_project_style_file(proj_dir: &Path) -> Option<(String, String)> {
    for rel in [
        "src/app/globals.css",
        "app/globals.css",
        "src/globals.css",
        "src/index.css",
        "src/theme.ts",
        "src/theme.js",
    ] {
        let full = proj_dir.join(rel);
        if full.is_file() {
            if let Ok(content) = fs::read_to_string(&full) {
                return Some((rel.to_string(), content));
            }
        }
    }
    None
}

fn rewrite_css_root_tokens(css_src: &str, p: &PaletteSpec) -> String {
    let vars = [
        ("--background", p.background.to_rgb_space()),
        ("--foreground", p.foreground.to_rgb_space()),
        ("--surface", p.surface.to_rgb_space()),
        ("--primary", p.primary.to_rgb_space()),
        ("--primary-foreground", p.primary_foreground.to_rgb_space()),
        ("--secondary", p.secondary.to_rgb_space()),
        ("--accent", p.accent.to_rgb_space()),
        ("--muted", p.muted.to_rgb_space()),
        ("--muted-foreground", p.muted_foreground.to_rgb_space()),
        ("--border", p.border.to_rgb_space()),
    ];

    // If :root block already exists, replace known tokens in-place or insert missing ones inside :root { ... }
    if let Ok(root_re) = regex::Regex::new(r"(?s)(:root\s*\{)(.*?)(\})") {
        if let Some(caps) = root_re.captures(css_src) {
            let mut body = caps.get(2).map(|m| m.as_str().to_string()).unwrap_or_default();
            for (var_name, rgb_val) in &vars {
                let pat = format!(r"(?m)^(\s*{}\s*:\s*)([^;\r\n]+)(;)", regex::escape(var_name));
                if let Ok(line_re) = regex::Regex::new(&pat) {
                    if line_re.is_match(&body) {
                        body = line_re
                            .replace_all(&body, format!("${{1}}{}${{3}}", rgb_val))
                            .to_string();
                    } else {
                        if !body.ends_with('\n') {
                            body.push('\n');
                        }
                        body.push_str(&format!("  {}: {};\n", var_name, rgb_val));
                    }
                }
            }
            let full_match = caps.get(0).unwrap();
            let mut out = String::with_capacity(css_src.len() + 128);
            out.push_str(&css_src[..full_match.start()]);
            out.push_str(":root {");
            out.push_str(&body);
            out.push('}');
            out.push_str(&css_src[full_match.end()..]);
            return out;
        }
    }

    // No :root block present — prepend semantic tokens after @tailwind directives if any
    let mut block = String::from(":root {\n");
    for (var_name, rgb_val) in &vars {
        block.push_str(&format!("  {}: {};\n", var_name, rgb_val));
    }
    block.push_str("}\n");

    if let Some(last_tw) = css_src.rmatch_indices("@tailwind ").next().map(|(i, _)| {
        css_src[i..]
            .find('\n')
            .map(|nl| i + nl + 1)
            .unwrap_or(css_src.len())
    }) {
        format!("{}\n{}{}", &css_src[..last_tw], block, &css_src[last_tw..])
    } else {
        format!("{}\n{}", block, css_src)
    }
}

fn rewrite_expo_theme_colors(theme_src: &str, p: &PaletteSpec) -> String {
    let pairs = [
        ("background", p.background.to_hex()),
        ("surface", p.surface.to_hex()),
        ("surfaceAlt", p.muted.to_hex()),
        ("primary", p.primary.to_hex()),
        ("primaryText", p.primary_foreground.to_hex()),
        ("secondary", p.secondary.to_hex()),
        ("text", p.foreground.to_hex()),
        ("textMuted", p.muted_foreground.to_hex()),
        ("border", p.border.to_hex()),
    ];
    let mut out = theme_src.to_string();
    for (key, hex_val) in &pairs {
        let pat = format!(
            r#"(?m)^(\s*{}\s*:\s*['"])(#[0-9a-fA-F]{{3,8}})(['"])"#,
            regex::escape(key)
        );
        if let Ok(re) = regex::Regex::new(&pat) {
            if re.is_match(&out) {
                out = re
                    .replace_all(&out, format!("${{1}}{}${{3}}", hex_val))
                    .to_string();
            }
        }
    }
    out
}

fn upsert_css_root_vars(css_src: &str, vars: &[(&str, String)]) -> String {
    if let Ok(root_re) = regex::Regex::new(r"(?s)(:root\s*\{)(.*?)(\})") {
        if let Some(caps) = root_re.captures(css_src) {
            let mut body = caps.get(2).map(|m| m.as_str().to_string()).unwrap_or_default();
            for (var_name, val) in vars {
                let pat = format!(r"(?m)^(\s*{}\s*:\s*)([^;\r\n]+)(;)", regex::escape(var_name));
                if let Ok(line_re) = regex::Regex::new(&pat) {
                    if line_re.is_match(&body) {
                        body = line_re
                            .replace_all(&body, |c: &regex::Captures| format!("{}{}{}", &c[1], val, &c[3]))
                            .to_string();
                    } else {
                        if !body.ends_with('\n') {
                            body.push('\n');
                        }
                        body.push_str(&format!("  {}: {};\n", var_name, val));
                    }
                }
            }
            let full_match = caps.get(0).unwrap();
            let mut out = String::with_capacity(css_src.len() + 128);
            out.push_str(&css_src[..full_match.start()]);
            out.push_str(":root {");
            out.push_str(&body);
            out.push('}');
            out.push_str(&css_src[full_match.end()..]);
            return out;
        }
    }

    let mut block = String::from(":root {\n");
    for (var_name, val) in vars {
        block.push_str(&format!("  {}: {};\n", var_name, val));
    }
    block.push_str("}\n");
    if let Some(last_tw) = css_src.rmatch_indices("@tailwind ").next().map(|(i, _)| {
        css_src[i..]
            .find('\n')
            .map(|nl| i + nl + 1)
            .unwrap_or(css_src.len())
    }) {
        format!("{}\n{}{}", &css_src[..last_tw], block, &css_src[last_tw..])
    } else {
        format!("{}\n{}", block, css_src)
    }
}

pub fn compose_variant_css_from_original(
    orig_css: &str,
    palette_id: &str,
    typography_id: &str,
    density_id: &str,
) -> String {
    let pal_id = if palette_id.is_empty() { "original" } else { palette_id };
    let typo_id = if typography_id.is_empty() { "original" } else { typography_id };
    let dens_id = if density_id.is_empty() { "original" } else { density_id };

    if pal_id == "original" && typo_id == "original" && dens_id == "original" {
        return orig_css.to_string();
    }

    let mut out = orig_css.to_string();
    if pal_id != "original" {
        if let Some(pal) = built_in_palettes().into_iter().find(|p| p.id == pal_id) {
            out = rewrite_css_root_tokens(&out, &pal);
        }
    }

    if typo_id != "original" {
        if let Some(tp) = built_in_typography_presets().into_iter().find(|t| t.id == typo_id) {
            out = upsert_css_root_vars(
                &out,
                &[
                    ("--font-heading", tp.font_heading.clone()),
                    ("--font-body", tp.font_body.clone()),
                    ("--font-mono", tp.font_mono.clone()),
                    ("--heading-tracking", tp.heading_tracking.clone()),
                ],
            );
            out.push_str(&format!(
                "\n/* AXON_VARIANT_TYPOGRAPHY_START */\nbody {{ font-family: var(--font-body); }}\nh1, h2, h3, h4 {{ font-family: var(--font-heading); letter-spacing: var(--heading-tracking); }}\ncode, pre, kbd, samp {{ font-family: var(--font-mono); }}\n/* AXON_VARIANT_TYPOGRAPHY_END */\n"
            ));
        }
    }

    if dens_id != "original" {
        if let Some(dp) = built_in_density_presets().into_iter().find(|d| d.id == dens_id) {
            out = upsert_css_root_vars(
                &out,
                &[
                    ("--density-scale", dp.density_scale.clone()),
                    ("--card-padding", dp.card_padding.clone()),
                    ("--section-gap", dp.section_gap.clone()),
                    ("--radius-base", dp.radius_base.clone()),
                ],
            );
            out.push_str(&format!(
                "\n/* AXON_VARIANT_DENSITY_START */\n.card, [class*='rounded-2xl'], [class*='rounded-xl'] {{ border-radius: var(--radius-base); }}\nmain > section + section {{ margin-top: var(--section-gap); }}\n/* AXON_VARIANT_DENSITY_END */\n"
            ));
        }
    }

    out
}

// ==================== COPY DICTIONARY & DETERMINISTIC JSX SLOT EXTRACTION ====================
// Zero BLAKE3 per-key hashing: stable copy.json keys OR deterministic JSX slot keys (<rel_path>::<tag>::<occ>)
// Never modifies JSX id attributes, className values, URLs, or TypeScript identifiers.

fn collect_source_files_sorted(root: &Path, sub: &Path, out: &mut Vec<PathBuf>) {
    if !sub.is_dir() {
        return;
    }
    let mut entries: Vec<_> = match fs::read_dir(sub) {
        Ok(rd) => rd.flatten().collect(),
        Err(_) => return,
    };
    entries.sort_by_key(|e| e.file_name());

    for ent in entries {
        let p = ent.path();
        let name = ent.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            if matches!(
                name.as_str(),
                "node_modules" | ".next" | "dist" | "target" | ".git" | ".axiom" | "src-tauri"
            ) {
                continue;
            }
            collect_source_files_sorted(root, &p, out);
        } else if p.is_file() {
            let low = name.to_lowercase();
            if low.ends_with(".tsx") || low.ends_with(".jsx") {
                out.push(p);
            }
        }
    }
}

fn find_copy_json_path(proj_dir: &Path) -> Option<PathBuf> {
    for rel in ["src/content/copy.json", "content/copy.json"] {
        let p = proj_dir.join(rel);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn flatten_json_copy(val: &Value, prefix: &str, out: &mut BTreeMap<String, String>) {
    match val {
        Value::Object(map) => {
            for (k, v) in map {
                let next = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{}.{}", prefix, k)
                };
                flatten_json_copy(v, &next, out);
            }
        }
        Value::String(s) => {
            if !s.trim().is_empty() {
                out.insert(prefix.to_string(), s.clone());
            }
        }
        _ => {}
    }
}

fn apply_flat_map_to_json(val: &mut Value, prefix: &str, map: &BTreeMap<String, String>) {
    match val {
        Value::Object(obj) => {
            for (k, v) in obj.iter_mut() {
                let next = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{}.{}", prefix, k)
                };
                apply_flat_map_to_json(v, &next, map);
            }
        }
        Value::String(s) => {
            if let Some(rep) = map.get(prefix) {
                *s = rep.clone();
            }
        }
        _ => {}
    }
}

fn is_human_copy_candidate(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.len() < 3 || trimmed.len() > 220 {
        return false;
    }
    if trimmed.contains('{')
        || trimmed.contains('}')
        || trimmed.contains("=>")
        || trimmed.contains("http://")
        || trimmed.contains("https://")
        || trimmed.contains("@/")
        || trimmed.starts_with('/')
        || trimmed.starts_with("text-")
        || trimmed.starts_with("bg-")
    {
        return false;
    }
    let alpha_cnt = trimmed.chars().filter(|c| c.is_alphabetic()).count();
    alpha_cnt >= 3
}

fn extract_jsx_id_attr(attrs: &str) -> Option<String> {
    let re = regex::Regex::new(r#"\bid\s*=\s*["']([a-zA-Z0-9_\-:.]+)["']"#).ok()?;
    re.captures(attrs)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Scans `.tsx`/`.jsx` files for static text inside user-facing typography/CTA tags
/// (`h1`, `h2`, `h3`, `h4`, `p`, `button`, `span`, `a`, `Link`).
/// Assigns tag-agnostic slot keys: `<rel_path>::id::<elem_id>` (when `id="..."` exists)
/// or `<rel_path>::slot::<idx>`, so turning `<a>` into `<p>` or inserting elements never shifts targets!
pub fn extract_project_copy_slots(proj_dir: &Path) -> (String, BTreeMap<String, String>) {
    if let Some(copy_path) = find_copy_json_path(proj_dir) {
        if let Ok(raw) = fs::read_to_string(&copy_path) {
            if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                let mut map = BTreeMap::new();
                flatten_json_copy(&val, "", &mut map);
                if !map.is_empty() {
                    return ("copy_json".to_string(), map);
                }
            }
        }
    }

    let mut files = Vec::new();
    let scan_root = if proj_dir.join("src").is_dir() {
        proj_dir.join("src")
    } else {
        proj_dir.to_path_buf()
    };
    collect_source_files_sorted(proj_dir, &scan_root, &mut files);

    files.sort_by_key(|p| {
        let rel = p
            .strip_prefix(proj_dir)
            .unwrap_or(p)
            .to_string_lossy()
            .replace('\\', "/")
            .to_lowercase();
        let priority = if rel.ends_with("/page.tsx") && (rel.starts_with("src/app/page") || rel == "app/page.tsx") {
            0
        } else if rel.contains("hero") || rel.contains("navbar") {
            1
        } else if rel.contains("pricing") || rel.contains("about") || rel.contains("dashboard") {
            2
        } else {
            3
        };
        (priority, rel)
    });

    let tag_re = regex::Regex::new(
        r"(?s)<(h1|h2|h3|h4|p|button|span|Link|a)\b([^>]*)>([^<>{}\r\n]+)</(?:h1|h2|h3|h4|p|button|span|Link|a)>",
    )
    .ok();

    let mut slots = BTreeMap::new();
    let Some(re) = tag_re else {
        return ("jsx_slots".to_string(), slots);
    };

    for file in files {
        if slots.len() >= MAX_COPY_SLOTS_PER_PROJECT {
            break;
        }
        let rel = file
            .strip_prefix(proj_dir)
            .unwrap_or(&file)
            .to_string_lossy()
            .replace('\\', "/");
        if rel.contains("/api/") {
            continue;
        }
        let Ok(src) = fs::read_to_string(&file) else {
            continue;
        };
        let mut slot_seq = 0usize;
        for caps in re.captures_iter(&src) {
            if slots.len() >= MAX_COPY_SLOTS_PER_PROJECT {
                break;
            }
            let attrs = caps.get(2).map(|m| m.as_str()).unwrap_or("");
            let inner = caps.get(3).map(|m| m.as_str()).unwrap_or("");
            if !is_human_copy_candidate(inner) {
                continue;
            }
            let normalized_ws: String = inner.split_whitespace().collect::<Vec<_>>().join(" ");
            if !is_human_copy_candidate(&normalized_ws) {
                continue;
            }
            let slot_key = if let Some(elem_id) = extract_jsx_id_attr(attrs) {
                let k = format!("{}::id::{}", rel, elem_id);
                if slots.contains_key(&k) {
                    let fk = format!("{}::slot::{}", rel, slot_seq);
                    slot_seq += 1;
                    fk
                } else {
                    k
                }
            } else {
                let fk = format!("{}::slot::{}", rel, slot_seq);
                slot_seq += 1;
                fk
            };
            slots.insert(slot_key, normalized_ws);
        }
    }

    ("jsx_slots".to_string(), slots)
}

fn apply_jsx_slots_to_disk(
    proj_dir: &Path,
    new_slots: &BTreeMap<String, String>,
    all_variants: &BTreeMap<String, CachedCopyVariant>,
) -> Result<(Vec<String>, usize), String> {
    let mut files_to_visit: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for k in new_slots.keys() {
        if let Some(rel) = k.split("::").next() {
            files_to_visit.insert(rel.to_string());
        }
    }

    let tag_re = regex::Regex::new(
        r"(?s)<(h1|h2|h3|h4|p|button|span|Link|a)\b([^>]*)>([^<>{}\r\n]+)(</(?:h1|h2|h3|h4|p|button|span|Link|a)>)",
    )
    .map_err(|e| e.to_string())?;

    let mut updated_files = Vec::new();
    let mut slots_updated = 0usize;

    for rel_path in files_to_visit {
        let full = proj_dir.join(&rel_path);
        if !full.is_file() {
            continue;
        }
        let Ok(src) = fs::read_to_string(&full) else {
            continue;
        };

        let prefix = format!("{}::", rel_path);
        // Build ID-keyed targets and content-anchored targets (agnostic to tag changes like <a> -> <p>)
        let mut by_id: HashMap<String, String> = HashMap::new();
        let mut slot_known_texts: Vec<(String, HashSet<String>, String)> = Vec::new();

        for (slot_key, target_val) in new_slots {
            if !slot_key.starts_with(&prefix) {
                continue;
            }
            if let Some(elem_id) = slot_key.strip_prefix(&format!("{}id::", prefix)) {
                by_id.insert(elem_id.to_string(), target_val.clone());
                continue;
            }
            // Collect every historical text seen for this slot across all cached variants
            let mut known = HashSet::new();
            known.insert(target_val.split_whitespace().collect::<Vec<_>>().join(" "));
            for v in all_variants.values() {
                if let Some(txt) = v.slots.get(slot_key) {
                    let norm = txt.split_whitespace().collect::<Vec<_>>().join(" ");
                    if !norm.is_empty() {
                        known.insert(norm);
                    }
                }
            }
            slot_known_texts.push((slot_key.clone(), known, target_val.clone()));
        }

        // Also map legacy `<rel_path>::<tag>::<occ>` keys from older `.axvc` files seamlessly by content matching!
        let mut consumed_slots: HashSet<String> = HashSet::new();
        let mut file_changed = false;
        let mut out = String::with_capacity(src.len() + 64);
        let mut last_end = 0usize;

        for caps in tag_re.captures_iter(&src) {
            let full_m = caps.get(0).unwrap();
            let tag = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let attrs = caps.get(2).map(|m| m.as_str()).unwrap_or("");
            let inner = caps.get(3).map(|m| m.as_str()).unwrap_or("");
            let close_tag = caps.get(4).map(|m| m.as_str()).unwrap_or("");

            if !is_human_copy_candidate(inner) {
                continue;
            }
            let norm_ws: String = inner.split_whitespace().collect::<Vec<_>>().join(" ");
            if !is_human_copy_candidate(&norm_ws) {
                continue;
            }

            let mut matched_replacement: Option<String> = None;

            // 1) Explicit id="..." match takes absolute priority (survives tag & position changes!)
            if let Some(elem_id) = extract_jsx_id_attr(attrs) {
                if let Some(repl) = by_id.get(&elem_id) {
                    matched_replacement = Some(repl.clone());
                }
            }

            // 2) Tag-agnostic content-anchored match across all known texts for unmatched slots
            if matched_replacement.is_none() {
                if let Some((slot_key, _, repl)) = slot_known_texts.iter().find(|(sk, known, _)| {
                    !consumed_slots.contains(sk) && known.contains(&norm_ws)
                }) {
                    consumed_slots.insert(slot_key.clone());
                    matched_replacement = Some(repl.clone());
                }
            }

            if let Some(replacement) = matched_replacement {
                let safe_repl = replacement.replace('<', "").replace('>', "").trim().to_string();
                if !safe_repl.is_empty() && safe_repl != norm_ws {
                    out.push_str(&src[last_end..full_m.start()]);
                    out.push_str(&format!("<{}{}>{}{}", tag, attrs, safe_repl, close_tag));
                    last_end = full_m.end();
                    file_changed = true;
                    slots_updated += 1;
                }
            }
        }

        if file_changed {
            out.push_str(&src[last_end..]);
            fs::write(&full, out).map_err(|e| format!("Failed writing {}: {}", rel_path, e))?;
            updated_files.push(rel_path);
        }
    }

    Ok((updated_files, slots_updated))
}

fn apply_slots_to_project(
    proj_dir: &Path,
    storage_mode: &str,
    slots: &BTreeMap<String, String>,
    all_variants: &BTreeMap<String, CachedCopyVariant>,
) -> Result<(Vec<String>, usize), String> {
    if storage_mode == "copy_json" {
        if let Some(copy_path) = find_copy_json_path(proj_dir) {
            let raw = fs::read_to_string(&copy_path).map_err(|e| e.to_string())?;
            let mut val: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
            apply_flat_map_to_json(&mut val, "", slots);
            let pretty = serde_json::to_string_pretty(&val).map_err(|e| e.to_string())?;
            fs::write(&copy_path, pretty).map_err(|e| e.to_string())?;
            let rel = copy_path
                .strip_prefix(proj_dir)
                .unwrap_or(&copy_path)
                .to_string_lossy()
                .replace('\\', "/");
            return Ok((vec![rel], slots.len()));
        }
    }
    apply_jsx_slots_to_disk(proj_dir, slots, all_variants)
}

fn extract_placeholders(s: &str) -> Vec<String> {
    let Ok(re) = regex::Regex::new(r"\{[a-zA-Z0-9_]+\}") else {
        return Vec::new();
    };
    let mut ph: Vec<String> = re.find_iter(s).map(|m| m.as_str().to_string()).collect();
    ph.sort();
    ph
}

fn validate_and_sanitize_rewritten_slots(
    base_slots: &BTreeMap<String, String>,
    ai_json: &Value,
) -> BTreeMap<String, String> {
    let mut validated = BTreeMap::new();
    let obj = ai_json
        .get("slots")
        .and_then(|v| v.as_object())
        .or_else(|| ai_json.as_object());

    for (k, orig_val) in base_slots {
        let orig_ph = extract_placeholders(orig_val);
        let cand_opt = obj
            .and_then(|m| m.get(k))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string());

        let chosen = match cand_opt {
            Some(c) if !c.is_empty() && extract_placeholders(&c) == orig_ph => {
                // Prevent extreme length blowups that break layouts
                if c.len() <= (orig_val.len() * 3).max(90) {
                    c.replace('<', "").replace('>', "")
                } else {
                    orig_val.clone()
                }
            }
            _ => orig_val.clone(),
        };
        validated.insert(k.clone(), chosen);
    }
    validated
}

// ==================== OLLAMA SAFE-ZONE COPYWRITING GENERATOR ====================

async fn generate_copy_tone_via_ollama(
    proj_name: &str,
    proj_desc: &str,
    tone_name: &str,
    tone_tagline: &str,
    tone_directive: &str,
    base_slots: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, String> {
    crate::orchestrator::notify_active_ai_started();

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(90))
        .build()
        .map_err(|e| e.to_string())?;

    let _ = crate::ollama::ollama_start_server().await;
    let settings = crate::project::get_axiom_settings();
    let requested_model = settings
        .get("modelId")
        .and_then(|v| v.as_str())
        .unwrap_or("qwen2.5-coder:7b");
    let model = crate::editor_ai::resolve_valid_ollama_model(&client, requested_model).await;

    let slots_json = serde_json::to_string_pretty(base_slots).map_err(|e| e.to_string())?;

    let sys = "You are an expert UX Copywriter. Output ONLY a valid raw JSON object mapping the exact input keys to rewritten strings in the requested tone. No markdown fences, no commentary.";
    let usr = format!(
        "Product: {}\nContext: {}\n\n\
         TARGET COPY STYLE: {} ({})\n\
         RULES:\n\
         - Style directive: {}\n\
         - Keep EVERY JSON key exact and unchanged.\n\
         - Keep EVERY placeholder like {{count}} or {{name}} intact.\n\
         - Match approximate length so buttons/cards never overflow.\n\
         - Output ONLY JSON.\n\n\
         INPUT SLOTS:\n{}",
        proj_name,
        proj_desc.chars().take(300).collect::<String>(),
        tone_name,
        tone_tagline,
        tone_directive,
        slots_json
    );

    let req = serde_json::json!({
        "model": model,
        "messages": [
            { "role": "system", "content": sys },
            { "role": "user", "content": usr }
        ],
        "stream": false,
        "options": crate::hardware::build_ollama_options(&model, 0.35, Some(2200))
    });

    let resp = client
        .post("http://127.0.0.1:11434/api/chat")
        .json(&req)
        .send()
        .await
        .map_err(|e| format!("Failed calling Ollama for copy rewrite: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("Ollama returned HTTP {}", resp.status()));
    }

    let body: Value = resp
        .json()
        .await
        .map_err(|e| format!("Invalid JSON from Ollama: {}", e))?;
    let content = body
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(|c| c.as_str())
        .unwrap_or("");

    let parsed = parse_json_loose(content)
        .ok_or_else(|| "Model did not return valid JSON for copy slots".to_string())?;

    Ok(validate_and_sanitize_rewritten_slots(base_slots, &parsed))
}

fn parse_json_loose(raw: &str) -> Option<Value> {
    let trimmed = raw.trim();
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        return Some(v);
    }
    if let (Some(s), Some(e)) = (trimmed.find('{'), trimmed.rfind('}')) {
        if e > s {
            return serde_json::from_str::<Value>(&trimmed[s..=e]).ok();
        }
    }
    None
}

// ==================== ARCHIVE INITIALIZATION & TAURI COMMANDS ====================

fn ensure_project_archive(project_id: &str) -> (PathBuf, String, String, String, ProjectVariantArchive) {
    let (proj_dir, name, desc, category) = load_project_meta(project_id);
    let mut archive = load_project_archive(project_id).unwrap_or_else(|| ProjectVariantArchive {
        schema_version: 1,
        project_id: project_id.to_string(),
        storage_mode: "jsx_slots".to_string(),
        active_palette_id: "original".to_string(),
        active_typography_id: "original".to_string(),
        active_density_id: "original".to_string(),
        original_css: None,
        original_css_path: None,
        active_copy_tone: "original".to_string(),
        updated_at: chrono::Utc::now().to_rfc3339(),
        custom_tones: BTreeMap::new(),
        copy_variants: BTreeMap::new(),
    });
    if archive.active_typography_id.is_empty() {
        archive.active_typography_id = "original".to_string();
    }
    if archive.active_density_id.is_empty() {
        archive.active_density_id = "original".to_string();
    }

    if !archive.copy_variants.contains_key("original") && proj_dir.is_dir() {
        let (mode, slots) = extract_project_copy_slots(&proj_dir);
        archive.storage_mode = mode;
        if !slots.is_empty() {
            archive.copy_variants.insert(
                "original".to_string(),
                CachedCopyVariant {
                    tone_id: "original".to_string(),
                    source: "original".to_string(),
                    updated_at: chrono::Utc::now().to_rfc3339(),
                    slots,
                },
            );
            archive.updated_at = chrono::Utc::now().to_rfc3339();
            let _ = save_project_archive(&archive);
        }
    }

    (proj_dir, name, desc, category, archive)
}

pub fn build_color_palettes_for_project(project_name: &str, project_desc: &str, category: &str) -> Vec<ColorPaletteChord> {
    let rec_id = recommend_palette_for_project(project_name, project_desc, category);
    let mut list: Vec<ColorPaletteChord> = built_in_palettes()
        .into_iter()
        .map(|p| {
            let fg_ratio = wcag_contrast_ratio(&p.foreground, &p.background);
            let pri_ratio = wcag_contrast_ratio(&p.primary_foreground, &p.primary);
            ColorPaletteChord {
                id: p.id.to_string(),
                name: p.name.to_string(),
                mood: p.mood.to_string(),
                is_dark: p.is_dark,
                recommended: p.id == rec_id,
                wcag_fg_ratio: fg_ratio,
                wcag_primary_ratio: pri_ratio,
                background: p.background.to_hex(),
                foreground: p.foreground.to_hex(),
                surface: p.surface.to_hex(),
                primary: p.primary.to_hex(),
                primary_foreground: p.primary_foreground.to_hex(),
                secondary: p.secondary.to_hex(),
                accent: p.accent.to_hex(),
                muted: p.muted.to_hex(),
                muted_foreground: p.muted_foreground.to_hex(),
                border: p.border.to_hex(),
                swatches: vec![
                    p.background.to_hex(),
                    p.surface.to_hex(),
                    p.primary.to_hex(),
                    p.accent.to_hex(),
                    p.foreground.to_hex(),
                ],
            }
        })
        .collect();

    list.sort_by_key(|c| (!c.recommended, c.is_dark, c.name.clone()));
    list
}

pub fn is_custom_qa_hardware_eligible() -> (bool, String) {
    let specs = crate::hardware::get_cached_hardware_specs();
    let vram_gb = specs.gpu.as_ref().map(|g| g.vram_gb).unwrap_or(0.0);
    let ram_gb = specs.ram_gb;
    let eligible = vram_gb >= 12.0 || ram_gb >= 32.0;
    let hint = if eligible {
        format!(
            "Unlocked ({:.1} GB RAM{}): interactive Smart Q&A custom copy styling ready.",
            ram_gb,
            if vram_gb > 0.0 { format!(", {:.1} GB VRAM", vram_gb) } else { String::new() }
        )
    } else {
        format!(
            "Requires >= 12 GB VRAM or >= 32 GB RAM for larger reasoning models (detected {:.1} GB RAM, {:.1} GB VRAM). Use the 8 built-in cached styles above on this machine.",
            ram_gb, vram_gb
        )
    };
    (eligible, hint)
}

#[tauri::command]
pub fn variant_get_project_state(project_id: String) -> Result<ProjectVariantState, String> {
    let (proj_dir, name, desc, category, archive) = ensure_project_archive(&project_id);
    let dom = resolve_project_domain_key(Some(&proj_dir), &name, &desc, &category);
    let rec_tone = copy_tone_for_domain(dom).to_string();
    let rec_palette = palette_for_domain(dom).to_string();
    let (custom_qa_eligible, custom_qa_hint) = is_custom_qa_hardware_eligible();

    let original_slot_count = archive
        .copy_variants
        .get("original")
        .map(|v| v.slots.len())
        .unwrap_or(0);

    let mut copy_tones = Vec::new();
    // Always include Original revert entry first
    copy_tones.push(CopyToneProfile {
        id: "original".to_string(),
        name: "Original Generated".to_string(),
        tagline: "Exact initial copy produced with your project".to_string(),
        directive: "Lossless snapshot of original copy".to_string(),
        recommended: false,
        cached: archive.copy_variants.contains_key("original"),
        is_active: archive.active_copy_tone == "original" || archive.active_copy_tone.is_empty(),
        slot_count: original_slot_count,
        source: "original".to_string(),
    });

    for t in built_in_tones() {
        let cached_entry = archive.copy_variants.get(t.id);
        copy_tones.push(CopyToneProfile {
            id: t.id.to_string(),
            name: t.name.to_string(),
            tagline: t.tagline.to_string(),
            directive: t.directive.to_string(),
            recommended: t.id == rec_tone,
            cached: cached_entry.is_some(),
            is_active: archive.active_copy_tone == t.id,
            slot_count: cached_entry.map(|v| v.slots.len()).unwrap_or(original_slot_count),
            source: cached_entry
                .map(|v| v.source.clone())
                .unwrap_or_else(|| "uncached".to_string()),
        });
    }

    for ct in archive.custom_tones.values() {
        let cached_entry = archive.copy_variants.get(&ct.id);
        copy_tones.push(CopyToneProfile {
            id: ct.id.clone(),
            name: ct.name.clone(),
            tagline: ct.tagline.clone(),
            directive: ct.directive.clone(),
            recommended: false,
            cached: cached_entry.is_some(),
            is_active: archive.active_copy_tone == ct.id,
            slot_count: cached_entry.map(|v| v.slots.len()).unwrap_or(original_slot_count),
            source: "custom_qa".to_string(),
        });
    }

    // Put active/recommended near top (after Original)
    let mut original_and_rest = Vec::with_capacity(copy_tones.len());
    if !copy_tones.is_empty() {
        original_and_rest.push(copy_tones.remove(0));
    }
    copy_tones.sort_by_key(|c| (!c.recommended, !c.cached, c.name.clone()));
    original_and_rest.extend(copy_tones);

    let archive_path = get_archive_path(&project_id);
    let cache_size_bytes = fs::metadata(&archive_path).map(|m| m.len()).unwrap_or(0);
    let color_palettes = build_color_palettes_for_project(&name, &desc, &category);
    let can_apply_palette = find_project_style_file(&proj_dir).is_some();

    let rec_typo = typography_for_domain(dom).to_string();
    let rec_density = density_for_domain(dom).to_string();
    let active_typo = if archive.active_typography_id.is_empty() {
        "original".to_string()
    } else {
        archive.active_typography_id.clone()
    };
    let active_dens = if archive.active_density_id.is_empty() {
        "original".to_string()
    } else {
        archive.active_density_id.clone()
    };

    let typography_presets = built_in_typography_presets()
        .into_iter()
        .map(|mut t| {
            t.recommended = t.id == rec_typo;
            t.is_active = t.id == active_typo;
            t
        })
        .collect();

    let density_presets = built_in_density_presets()
        .into_iter()
        .map(|mut d| {
            d.recommended = d.id == rec_density;
            d.is_active = d.id == active_dens;
            d
        })
        .collect();

    Ok(ProjectVariantState {
        project_id,
        storage_mode: archive.storage_mode,
        recommended_tone_id: rec_tone,
        recommended_palette_id: rec_palette,
        recommended_typography_id: rec_typo,
        recommended_density_id: rec_density,
        active_copy_tone: if archive.active_copy_tone.is_empty() {
            "original".to_string()
        } else {
            archive.active_copy_tone
        },
        active_palette_id: if archive.active_palette_id.is_empty() {
            "original".to_string()
        } else {
            archive.active_palette_id
        },
        active_typography_id: active_typo,
        active_density_id: active_dens,
        cache_size_bytes,
        cached_tones_count: archive.copy_variants.len(),
        copy_tones: original_and_rest,
        color_palettes,
        typography_presets,
        density_presets,
        can_apply_palette,
        custom_qa_eligible,
        custom_qa_hint,
    })
}

fn apply_composed_style_to_project(
    proj_dir: &Path,
    archive: &mut ProjectVariantArchive,
) -> Result<(String, usize), String> {
    let (rel_path, cur_css) = find_project_style_file(proj_dir)
        .ok_or_else(|| "No globals.css or theme.ts found in project.".to_string())?;

    if archive.original_css.is_none() {
        archive.original_css = Some(cur_css.clone());
        archive.original_css_path = Some(rel_path.clone());
    }
    let orig_css = archive.original_css.as_deref().unwrap_or(&cur_css);

    let next_css = if rel_path.ends_with(".ts") || rel_path.ends_with(".js") {
        if archive.active_palette_id == "original" {
            orig_css.to_string()
        } else {
            let pal = built_in_palettes()
                .into_iter()
                .find(|p| p.id == archive.active_palette_id)
                .ok_or_else(|| format!("Unknown color palette '{}'", archive.active_palette_id))?;
            rewrite_expo_theme_colors(orig_css, &pal)
        }
    } else {
        compose_variant_css_from_original(
            orig_css,
            &archive.active_palette_id,
            &archive.active_typography_id,
            &archive.active_density_id,
        )
    };

    fs::write(proj_dir.join(&rel_path), &next_css)
        .map_err(|e| format!("Failed updating {}: {}", rel_path, e))?;
    Ok((rel_path, 10))
}

#[tauri::command]
pub fn variant_apply_color_palette(project_id: String, palette_id: String) -> Result<VariantApplyResult, String> {
    let t0 = std::time::Instant::now();
    let (proj_dir, _name, _desc, _cat, mut archive) = ensure_project_archive(&project_id);
    if !proj_dir.is_dir() {
        return Err("Project directory not found".to_string());
    }

    let label = if palette_id == "original" {
        if archive.original_css.is_none() {
            return Err("Original palette snapshot not stored yet.".to_string());
        }
        "Original Theme".to_string()
    } else {
        let pal = built_in_palettes()
            .into_iter()
            .find(|p| p.id == palette_id)
            .ok_or_else(|| format!("Unknown color palette '{}'", palette_id))?;
        pal.name.to_string()
    };

    archive.active_palette_id = palette_id.clone();
    let (rel_path, slots_updated) = apply_composed_style_to_project(&proj_dir, &mut archive)?;
    archive.updated_at = chrono::Utc::now().to_rfc3339();
    let _ = save_project_archive(&archive);

    Ok(VariantApplyResult {
        success: true,
        kind: "palette".to_string(),
        variant_id: palette_id,
        label: label.clone(),
        from_cache: true,
        latency_ms: t0.elapsed().as_millis() as u64,
        updated_files: vec![rel_path],
        slots_updated,
        message: format!("Applied '{}' palette instantaneously.", label),
    })
}

#[tauri::command]
pub fn variant_apply_typography(project_id: String, preset_id: String) -> Result<VariantApplyResult, String> {
    let t0 = std::time::Instant::now();
    let (proj_dir, _name, _desc, _cat, mut archive) = ensure_project_archive(&project_id);
    if !proj_dir.is_dir() {
        return Err("Project directory not found".to_string());
    }

    let label = if preset_id == "original" {
        "Original Typography".to_string()
    } else {
        built_in_typography_presets()
            .into_iter()
            .find(|t| t.id == preset_id)
            .map(|t| t.name)
            .ok_or_else(|| format!("Unknown typography preset '{}'", preset_id))?
    };

    archive.active_typography_id = preset_id.clone();
    let (rel_path, _) = apply_composed_style_to_project(&proj_dir, &mut archive)?;
    archive.updated_at = chrono::Utc::now().to_rfc3339();
    let _ = save_project_archive(&archive);

    Ok(VariantApplyResult {
        success: true,
        kind: "typography".to_string(),
        variant_id: preset_id,
        label: label.clone(),
        from_cache: true,
        latency_ms: t0.elapsed().as_millis() as u64,
        updated_files: vec![rel_path],
        slots_updated: 4,
        message: format!("Applied '{}' typography preset instantaneously.", label),
    })
}

#[tauri::command]
pub fn variant_apply_density(project_id: String, preset_id: String) -> Result<VariantApplyResult, String> {
    let t0 = std::time::Instant::now();
    let (proj_dir, _name, _desc, _cat, mut archive) = ensure_project_archive(&project_id);
    if !proj_dir.is_dir() {
        return Err("Project directory not found".to_string());
    }

    let label = if preset_id == "original" {
        "Original Density".to_string()
    } else {
        built_in_density_presets()
            .into_iter()
            .find(|d| d.id == preset_id)
            .map(|d| d.name)
            .ok_or_else(|| format!("Unknown density preset '{}'", preset_id))?
    };

    archive.active_density_id = preset_id.clone();
    let (rel_path, _) = apply_composed_style_to_project(&proj_dir, &mut archive)?;
    archive.updated_at = chrono::Utc::now().to_rfc3339();
    let _ = save_project_archive(&archive);

    Ok(VariantApplyResult {
        success: true,
        kind: "density".to_string(),
        variant_id: preset_id,
        label: label.clone(),
        from_cache: true,
        latency_ms: t0.elapsed().as_millis() as u64,
        updated_files: vec![rel_path],
        slots_updated: 4,
        message: format!("Applied '{}' layout density instantaneously.", label),
    })
}

pub fn collect_variant_telemetry_distributions() -> (
    BTreeMap<String, usize>,
    BTreeMap<String, usize>,
    BTreeMap<String, usize>,
    BTreeMap<String, usize>,
    bool,
) {
    let mut palettes: BTreeMap<String, usize> = BTreeMap::new();
    let mut tones: BTreeMap<String, usize> = BTreeMap::new();
    let mut typos: BTreeMap<String, usize> = BTreeMap::new();
    let mut densities: BTreeMap<String, usize> = BTreeMap::new();

    let dir = get_variant_cache_dir();
    if let Ok(rd) = fs::read_dir(&dir) {
        for ent in rd.flatten() {
            let p = ent.path();
            if p.extension().and_then(|s| s.to_str()) != Some("axvc") {
                continue;
            }
            if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                if let Some(arc) = load_project_archive(stem) {
                    if !arc.active_palette_id.is_empty() {
                        *palettes.entry(arc.active_palette_id).or_insert(0) += 1;
                    }
                    if !arc.active_copy_tone.is_empty() {
                        let key = if arc.active_copy_tone.starts_with("custom_") {
                            "custom_qa".to_string()
                        } else {
                            arc.active_copy_tone
                        };
                        *tones.entry(key).or_insert(0) += 1;
                    }
                    if !arc.active_typography_id.is_empty() {
                        *typos.entry(arc.active_typography_id).or_insert(0) += 1;
                    }
                    if !arc.active_density_id.is_empty() {
                        *densities.entry(arc.active_density_id).or_insert(0) += 1;
                    }
                }
            }
        }
    }

    let wcag_all_pass = built_in_palettes()
        .iter()
        .all(|p| wcag_contrast_ratio(&p.background, &p.foreground) >= 4.5);
    (palettes, tones, typos, densities, wcag_all_pass)
}

#[tauri::command]
pub async fn variant_apply_copy_tone(
    project_id: String,
    tone_id: String,
    force_regenerate: Option<bool>,
) -> Result<VariantApplyResult, String> {
    let t0 = std::time::Instant::now();
    let force = force_regenerate.unwrap_or(false);
    let (proj_dir, name, desc, _cat, mut archive) = ensure_project_archive(&project_id);
    if !proj_dir.is_dir() {
        return Err("Project directory not found".to_string());
    }

    let original_slots = archive
        .copy_variants
        .get("original")
        .map(|v| v.slots.clone())
        .unwrap_or_default();

    if original_slots.is_empty() {
        return Err("No extractable copy slots found in this project yet.".to_string());
    }

    // 1. Cache HIT (or revert to original): 0 LLM tokens, < 5 ms swap!
    if tone_id == "original" || (!force && archive.copy_variants.contains_key(&tone_id)) {
        let cached = archive
            .copy_variants
            .get(&tone_id)
            .ok_or_else(|| format!("Cached variant '{}' missing", tone_id))?
            .clone();
        let label = if tone_id == "original" {
            "Original Generated".to_string()
        } else if let Some(ct) = archive.custom_tones.get(&tone_id) {
            ct.name.clone()
        } else {
            built_in_tones()
                .into_iter()
                .find(|t| t.id == tone_id)
                .map(|t| t.name.to_string())
                .unwrap_or_else(|| tone_id.clone())
        };

        let (updated_files, slots_updated) = apply_slots_to_project(
            &proj_dir,
            &archive.storage_mode,
            &cached.slots,
            &archive.copy_variants,
        )?;

        archive.active_copy_tone = tone_id.clone();
        archive.updated_at = chrono::Utc::now().to_rfc3339();
        let _ = save_project_archive(&archive);

        return Ok(VariantApplyResult {
            success: true,
            kind: "copy_tone".to_string(),
            variant_id: tone_id,
            label: label.clone(),
            from_cache: true,
            latency_ms: t0.elapsed().as_millis() as u64,
            updated_files,
            slots_updated,
            message: format!("Switched instantly to cached '{}' copy.", label),
        });
    }

    // 2. Cache MISS (or force_regenerate): Generate via local Ollama using ONLY original_slots
    let (tone_name, tone_tagline, tone_directive, tone_source) =
        if let Some(ct) = archive.custom_tones.get(&tone_id) {
            (ct.name.clone(), ct.tagline.clone(), ct.directive.clone(), "custom_qa".to_string())
        } else {
            let tone = built_in_tones()
                .into_iter()
                .find(|t| t.id == tone_id)
                .ok_or_else(|| format!("Unknown copy tone '{}'", tone_id))?;
            (
                tone.name.to_string(),
                tone.tagline.to_string(),
                tone.directive.to_string(),
                "manual".to_string(),
            )
        };

    let rewritten = generate_copy_tone_via_ollama(
        &name,
        &desc,
        &tone_name,
        &tone_tagline,
        &tone_directive,
        &original_slots,
    )
    .await?;
    let (updated_files, slots_updated) = apply_slots_to_project(
        &proj_dir,
        &archive.storage_mode,
        &rewritten,
        &archive.copy_variants,
    )?;

    archive.copy_variants.insert(
        tone_id.clone(),
        CachedCopyVariant {
            tone_id: tone_id.clone(),
            source: tone_source,
            updated_at: chrono::Utc::now().to_rfc3339(),
            slots: rewritten,
        },
    );
    archive.active_copy_tone = tone_id.clone();
    archive.updated_at = chrono::Utc::now().to_rfc3339();
    let _ = save_project_archive(&archive);

    Ok(VariantApplyResult {
        success: true,
        kind: "copy_tone".to_string(),
        variant_id: tone_id,
        label: tone_name.clone(),
        from_cache: false,
        latency_ms: t0.elapsed().as_millis() as u64,
        updated_files,
        slots_updated,
        message: format!("Generated and cached '{}' copy ({} slots).", tone_name, slots_updated),
    })
}

/// Interactive Smart Q&A Copy Strategist (unlocked when >= 12 GB VRAM or >= 32 GB RAM).
/// Asks targeted discovery questions about target audience, conversion goal, and brand personality,
/// then synthesizes a reusable style directive when ready.
#[tauri::command]
pub async fn variant_custom_copy_qa_turn(
    project_id: String,
    messages: Vec<Value>,
) -> Result<CustomCopyQaReply, String> {
    let (eligible, hint) = is_custom_qa_hardware_eligible();
    if !eligible {
        return Err(hint);
    }
    crate::orchestrator::notify_active_ai_started();

    let (_proj_dir, name, desc, category, archive) = ensure_project_archive(&project_id);
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(90))
        .build()
        .map_err(|e| e.to_string())?;
    let _ = crate::ollama::ollama_start_server().await;

    let settings = crate::project::get_axiom_settings();
    let requested_model = settings
        .get("modelId")
        .and_then(|v| v.as_str())
        .unwrap_or("qwen2.5-coder:14b");
    let model = crate::editor_ai::resolve_valid_ollama_model(&client, requested_model).await;

    let sample_slots: Vec<String> = archive
        .copy_variants
        .get("original")
        .map(|v| v.slots.values().take(6).cloned().collect())
        .unwrap_or_default();

    let sys = format!(
        "You are a Senior UX Conversion & Brand Copy Strategist inside Axiom Forge.\n\
         Product: '{}' (Category: {}). Context: {}\n\
         Sample UI headlines/CTAs: {}\n\n\
         Your job: hold a concise, high-signal discovery Q&A (1-3 focused questions per turn) to help the creator design a bespoke copywriting voice grounded in proven conversion and UX clarity practices.\n\
         Reply ONLY as a single raw JSON object:\n\
         {{\n\
           \"assistantMessage\": \"Your concise, practical response + focused question(s) or recommendation\",\n\
           \"readyToGenerate\": true or false,\n\
           \"suggestedStyleName\": \"Short 2-4 word name once ready (or null)\",\n\
           \"synthesizedDirective\": \"Concrete 1-2 sentence copywriting directive specifying tone, CTA style, proof points, and reading level (or null)\"\n\
         }}\n\
         Set `readyToGenerate: true` as soon as you have enough clarity to propose a complete style directive.",
        name,
        if category.is_empty() { "General" } else { &category },
        desc.chars().take(350).collect::<String>(),
        serde_json::to_string(&sample_slots).unwrap_or_default()
    );

    let mut ollama_msgs = vec![serde_json::json!({ "role": "system", "content": sys })];
    for m in messages.into_iter().take(12) {
        let role = m.get("role").and_then(|v| v.as_str()).unwrap_or("user");
        let content = m.get("content").and_then(|v| v.as_str()).unwrap_or("");
        if !content.trim().is_empty() && (role == "user" || role == "assistant") {
            ollama_msgs.push(serde_json::json!({ "role": role, "content": content }));
        }
    }
    if ollama_msgs.len() == 1 {
        ollama_msgs.push(serde_json::json!({
            "role": "user",
            "content": "Start the copywriting style consultation for my app: briefly assess the product and ask 2-3 smart questions to tailor the voice and conversion strategy."
        }));
    }

    let req = serde_json::json!({
        "model": model,
        "messages": ollama_msgs,
        "stream": false,
        "options": crate::hardware::build_ollama_options(&model, 0.4, Some(900))
    });

    let resp = client
        .post("http://127.0.0.1:11434/api/chat")
        .json(&req)
        .send()
        .await
        .map_err(|e| format!("Failed calling Ollama for Q&A: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("Ollama returned HTTP {}", resp.status()));
    }
    let body: Value = resp.json().await.map_err(|e| e.to_string())?;
    let raw_content = body
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(|c| c.as_str())
        .unwrap_or("")
        .trim()
        .to_string();

    if let Some(parsed) = parse_json_loose(&raw_content) {
        let msg = parsed
            .get("assistantMessage")
            .and_then(|v| v.as_str())
            .unwrap_or(&raw_content)
            .to_string();
        let ready = parsed
            .get("readyToGenerate")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let style_name = parsed
            .get("suggestedStyleName")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let directive = parsed
            .get("synthesizedDirective")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        return Ok(CustomCopyQaReply {
            assistant_message: msg,
            ready_to_generate: ready,
            suggested_style_name: style_name,
            synthesized_directive: directive,
            model_used: model,
        });
    }

    Ok(CustomCopyQaReply {
        assistant_message: raw_content,
        ready_to_generate: false,
        suggested_style_name: None,
        synthesized_directive: None,
        model_used: model,
    })
}

/// Generates, caches (in .axvc under `custom_tones`), and activates a bespoke copy style from Q&A output.
#[tauri::command]
pub async fn variant_generate_custom_copy_style(
    project_id: String,
    style_name: String,
    directive: String,
) -> Result<VariantApplyResult, String> {
    let t0 = std::time::Instant::now();
    let (eligible, hint) = is_custom_qa_hardware_eligible();
    if !eligible {
        return Err(hint);
    }

    let clean_name = style_name.trim();
    let clean_dir = directive.trim();
    if clean_name.is_empty() || clean_dir.is_empty() {
        return Err("Style name and directive are required.".to_string());
    }

    let (proj_dir, name, desc, _cat, mut archive) = ensure_project_archive(&project_id);
    if !proj_dir.is_dir() {
        return Err("Project directory not found".to_string());
    }

    let original_slots = archive
        .copy_variants
        .get("original")
        .map(|v| v.slots.clone())
        .unwrap_or_default();
    if original_slots.is_empty() {
        return Err("No extractable copy slots found in this project yet.".to_string());
    }

    let slug: String = clean_name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect::<String>()
        .trim_matches('_')
        .to_string();
    let custom_id = format!("custom_{}", if slug.is_empty() { "style" } else { &slug });
    let short_tag = clean_dir.chars().take(78).collect::<String>();

    let rewritten = generate_copy_tone_via_ollama(
        &name,
        &desc,
        clean_name,
        &short_tag,
        clean_dir,
        &original_slots,
    )
    .await?;
    let (updated_files, slots_updated) = apply_slots_to_project(
        &proj_dir,
        &archive.storage_mode,
        &rewritten,
        &archive.copy_variants,
    )?;

    archive.custom_tones.insert(
        custom_id.clone(),
        CustomToneMeta {
            id: custom_id.clone(),
            name: clean_name.to_string(),
            tagline: if clean_dir.chars().count() > 78 {
                format!("{}...", short_tag)
            } else {
                short_tag
            },
            directive: clean_dir.to_string(),
        },
    );
    archive.copy_variants.insert(
        custom_id.clone(),
        CachedCopyVariant {
            tone_id: custom_id.clone(),
            source: "custom_qa".to_string(),
            updated_at: chrono::Utc::now().to_rfc3339(),
            slots: rewritten,
        },
    );
    archive.active_copy_tone = custom_id.clone();
    archive.updated_at = chrono::Utc::now().to_rfc3339();
    let _ = save_project_archive(&archive);

    Ok(VariantApplyResult {
        success: true,
        kind: "copy_tone".to_string(),
        variant_id: custom_id,
        label: clean_name.to_string(),
        from_cache: false,
        latency_ms: t0.elapsed().as_millis() as u64,
        updated_files,
        slots_updated,
        message: format!("Generated and cached custom '{}' style ({} slots).", clean_name, slots_updated),
    })
}

/// Called strictly by the opt-in background Idle Variant Worker.
/// Generates & caches ONE uncached recommended alternative copy tone without modifying files on disk,
/// so switching later is instant while user code stays untouched.
pub async fn prewarm_one_idle_tone_for_project(project_id: &str) -> Result<Option<String>, String> {
    let (proj_dir, name, desc, category, mut archive) = ensure_project_archive(project_id);
    if !proj_dir.is_dir() {
        return Ok(None);
    }
    let original_slots = match archive.copy_variants.get("original") {
        Some(v) if !v.slots.is_empty() => v.slots.clone(),
        _ => return Ok(None),
    };

    let rec_id = recommend_copy_tone_for_project(&name, &desc, &category);
    let candidate_order = [rec_id, "executive_crisp", "warm_editorial", "trust_clarity", "bold_conversion"];
    let next_tone_id = candidate_order
        .into_iter()
        .find(|id| !archive.copy_variants.contains_key(*id));

    let Some(tone_id) = next_tone_id else {
        return Ok(None);
    };

    if crate::orchestrator::is_idle_worker_preempted() {
        return Ok(None);
    }

    let Some(tone) = built_in_tones().into_iter().find(|t| t.id == tone_id) else {
        return Ok(None);
    };

    let rewritten = generate_copy_tone_via_ollama(
        &name,
        &desc,
        tone.name,
        tone.tagline,
        tone.directive,
        &original_slots,
    )
    .await?;
    if crate::orchestrator::is_idle_worker_preempted() {
        return Ok(None);
    }

    archive.copy_variants.insert(
        tone_id.to_string(),
        CachedCopyVariant {
            tone_id: tone_id.to_string(),
            source: "idle_cron".to_string(),
            updated_at: chrono::Utc::now().to_rfc3339(),
            slots: rewritten,
        },
    );
    archive.updated_at = chrono::Utc::now().to_rfc3339();
    let _ = save_project_archive(&archive);

    Ok(Some(tone.name.to_string()))
}

#[tauri::command]
pub fn variant_get_cache_stats() -> Result<VariantCacheStats, String> {
    let dir = get_variant_cache_dir();
    let max_mb = crate::project::get_axiom_settings()
        .get("variantCacheMaxMb")
        .and_then(|v| v.as_u64())
        .unwrap_or(50)
        .clamp(10, 500);
    let mut total_files = 0usize;
    let mut total_bytes = 0u64;
    if dir.is_dir() {
        if let Ok(rd) = fs::read_dir(&dir) {
            for ent in rd.flatten() {
                let p = ent.path();
                if p.extension().and_then(|s| s.to_str()) == Some("axvc") {
                    total_files += 1;
                    total_bytes += ent.metadata().map(|m| m.len()).unwrap_or(0);
                }
            }
        }
    }
    Ok(VariantCacheStats {
        total_files,
        total_bytes,
        max_bytes: max_mb * 1024 * 1024,
        cache_dir: dir.to_string_lossy().to_string(),
    })
}

#[tauri::command]
pub fn variant_clear_project_cache(project_id: String) -> Result<bool, String> {
    let path = get_archive_path(&project_id);
    if path.exists() {
        fs::remove_file(&path).map_err(|e| e.to_string())?;
        return Ok(true);
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_builtin_palettes_pass_wcag_aa_contrast() {
        for p in built_in_palettes() {
            let fg_bg = wcag_contrast_ratio(&p.foreground, &p.background);
            let pri_fg = wcag_contrast_ratio(&p.primary_foreground, &p.primary);
            assert!(
                fg_bg >= 4.5,
                "Palette '{}' foreground/background contrast {} < 4.5",
                p.id,
                fg_bg
            );
            assert!(
                pri_fg >= 4.5,
                "Palette '{}' primary/primary_foreground contrast {} < 4.5",
                p.id,
                pri_fg
            );
        }
    }

    #[test]
    fn domain_recommendations_map_accurately() {
        assert_eq!(
            recommend_copy_tone_for_project("LedgerFlow", "Automated invoice & fintech billing engine", "FinTech"),
            "trust_clarity"
        );
        assert_eq!(
            recommend_palette_for_project("LedgerFlow", "Automated invoice & fintech billing engine", "FinTech"),
            "midnight_fintech"
        );
        assert_eq!(
            recommend_copy_tone_for_project("StayCamp", "Outdoor rental marketplace & glamping booking", "E-Commerce"),
            "warm_editorial"
        );
        assert_eq!(
            recommend_palette_for_project("StayCamp", "Outdoor rental marketplace & glamping booking", "E-Commerce"),
            "editorial_terracotta"
        );
        assert_eq!(
            recommend_copy_tone_for_project("AxonOnto", "Neuro-symbolic reasoning & protocol compiler", "DevTools"),
            "technical_precision"
        );
        assert_eq!(
            recommend_copy_tone_for_project("OpsAdmin", "Internal admin panel & CRUD inventory utility", "Internal Tool"),
            "neutral_standard"
        );
    }

    #[test]
    fn rewrite_css_root_tokens_preserves_structure_and_updates_rgb_vars() {
        let css = "@tailwind base;\n@tailwind components;\n@tailwind utilities;\n\n:root {\n  --background: 248 250 252;\n  --primary: 79 70 229;\n}\n";
        let pal = built_in_palettes()
            .into_iter()
            .find(|p| p.id == "clinical_emerald")
            .unwrap();
        let updated = rewrite_css_root_tokens(css, &pal);
        assert!(updated.contains("--primary: 15 118 110;"));
        assert!(updated.contains("--background: 246 252 250;"));
        assert!(updated.contains("--surface: 255 255 255;"));
        assert!(updated.contains("@tailwind utilities;"));
    }

    #[test]
    fn jsx_slot_extraction_and_swap_preserves_ids_and_reverts_cleanly() {
        let tmp = std::env::temp_dir().join(format!("axiom_vc_test_{}", uuid::Uuid::new_v4()));
        let page_dir = tmp.join("src/app");
        fs::create_dir_all(&page_dir).unwrap();
        let page_path = page_dir.join("page.tsx");
        let orig_tsx = r#"export default function Home() {
  return (
    <main id="hero-root" className="min-h-screen">
      <h1 id="main-title" className="text-4xl font-bold">Automate your clinical intake workflow</h1>
      <button id="cta-btn" className="bg-primary text-white">Start Free Trial</button>
    </main>
  );
}"#;
        fs::write(&page_path, orig_tsx).unwrap();

        let (mode, slots) = extract_project_copy_slots(&tmp);
        assert_eq!(mode, "jsx_slots");
        assert_eq!(slots.get("src/app/page.tsx::id::main-title").map(|s| s.as_str()), Some("Automate your clinical intake workflow"));
        assert_eq!(slots.get("src/app/page.tsx::id::cta-btn").map(|s| s.as_str()), Some("Start Free Trial"));

        let mut new_slots = slots.clone();
        new_slots.insert("src/app/page.tsx::id::main-title".to_string(), "Trusted intake clarity for modern clinics".to_string());
        new_slots.insert("src/app/page.tsx::id::cta-btn".to_string(), "Book a Demo".to_string());

        let mut variants = BTreeMap::new();
        variants.insert(
            "original".to_string(),
            CachedCopyVariant {
                tone_id: "original".to_string(),
                source: "original".to_string(),
                updated_at: "2026-12-13T18:00:00Z".to_string(),
                slots: slots.clone(),
            },
        );

        let (changed, count) = apply_jsx_slots_to_disk(&tmp, &new_slots, &variants).unwrap();
        assert_eq!(count, 2);
        assert_eq!(changed, vec!["src/app/page.tsx".to_string()]);

        let modified = fs::read_to_string(&page_path).unwrap();
        assert!(modified.contains(r#"id="hero-root""#));
        assert!(modified.contains(r#"id="main-title""#));
        assert!(modified.contains(r#"id="cta-btn""#));
        assert!(modified.contains("Trusted intake clarity for modern clinics"));
        assert!(modified.contains("Book a Demo"));

        // Revert back to original
        let (_, rev_count) = apply_jsx_slots_to_disk(&tmp, &slots, &variants).unwrap();
        assert_eq!(rev_count, 2);
        let reverted = fs::read_to_string(&page_path).unwrap();
        assert_eq!(reverted, orig_tsx);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn jsx_tag_change_a_to_p_and_insertion_has_zero_slot_shift() {
        let tmp = std::env::temp_dir().join(format!("axiom_vc_tag_test_{}", uuid::Uuid::new_v4()));
        let page_dir = tmp.join("src/app");
        fs::create_dir_all(&page_dir).unwrap();
        let page_path = page_dir.join("page.tsx");

        // Initial generated file has an <a> tag and a <p> tag without explicit IDs
        let initial_tsx = r#"export default function Promo() {
  return (
    <section>
      <a href="/go" className="link">Read our security report</a>
      <p className="desc">Built for reliable local workflows</p>
    </section>
  );
}"#;
        fs::write(&page_path, initial_tsx).unwrap();

        let (_mode, orig_slots) = extract_project_copy_slots(&tmp);
        assert_eq!(orig_slots.get("src/app/page.tsx::slot::0").map(|s| s.as_str()), Some("Read our security report"));
        assert_eq!(orig_slots.get("src/app/page.tsx::slot::1").map(|s| s.as_str()), Some("Built for reliable local workflows"));

        let mut alt_slots = BTreeMap::new();
        alt_slots.insert("src/app/page.tsx::slot::0".to_string(), "Inspect our security architecture".to_string());
        alt_slots.insert("src/app/page.tsx::slot::1".to_string(), "Deterministic workflows without cloud lock-in".to_string());

        let mut variants = BTreeMap::new();
        variants.insert(
            "original".to_string(),
            CachedCopyVariant {
                tone_id: "original".to_string(),
                source: "original".to_string(),
                updated_at: "2026-12-13T18:00:00Z".to_string(),
                slots: orig_slots.clone(),
            },
        );
        variants.insert(
            "technical_precision".to_string(),
            CachedCopyVariant {
                tone_id: "technical_precision".to_string(),
                source: "manual".to_string(),
                updated_at: "2026-12-13T18:01:00Z".to_string(),
                slots: alt_slots.clone(),
            },
        );

        // User asks Editor AI to "turn off the link and make it plain text <p>" + adds a new <span> banner above!
        let user_edited_tsx = r#"export default function Promo() {
  return (
    <section>
      <span className="badge">Custom New Notice</span>
      <p className="link">Read our security report</p>
      <p className="desc">Built for reliable local workflows</p>
    </section>
  );
}"#;
        fs::write(&page_path, user_edited_tsx).unwrap();

        // Switching to cached technical_precision MUST update BOTH original texts cleanly despite <a> -> <p> and new <span> above,
        // and MUST NEVER touch "Custom New Notice"!
        let (_changed, updated_count) = apply_jsx_slots_to_disk(&tmp, &alt_slots, &variants).unwrap();
        assert_eq!(updated_count, 2);
        let after = fs::read_to_string(&page_path).unwrap();
        assert!(after.contains(r#"<span className="badge">Custom New Notice</span>"#));
        assert!(after.contains(r#"<p className="link">Inspect our security architecture</p>"#));
        assert!(after.contains(r#"<p className="desc">Deterministic workflows without cloud lock-in</p>"#));

        // Switching back to original still works cleanly on the <p> tag!
        let (_, rev_count) = apply_jsx_slots_to_disk(&tmp, &orig_slots, &variants).unwrap();
        assert_eq!(rev_count, 2);
        let reverted = fs::read_to_string(&page_path).unwrap();
        assert!(reverted.contains(r#"<p className="link">Read our security report</p>"#));
        assert!(reverted.contains(r#"<span className="badge">Custom New Notice</span>"#));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn copy_json_gzip_archive_roundtrip_and_placeholder_validation() {
        let base = BTreeMap::from([
            ("hero.title".to_string(), "Launch faster with {count} templates".to_string()),
            ("hero.cta".to_string(), "Get Started".to_string()),
        ]);
        let bad_ai = serde_json::json!({
            "hero.title": "Launch faster today", // dropped {count} -> must fall back!
            "hero.cta": "Explore Workspace"
        });
        let sanitized = validate_and_sanitize_rewritten_slots(&base, &bad_ai);
        assert_eq!(sanitized.get("hero.title").unwrap(), "Launch faster with {count} templates");
        assert_eq!(sanitized.get("hero.cta").unwrap(), "Explore Workspace");

        let archive = ProjectVariantArchive {
            schema_version: 1,
            project_id: format!("test_proj_{}", uuid::Uuid::new_v4()),
            storage_mode: "copy_json".to_string(),
            active_palette_id: "indigo_executive".to_string(),
            active_typography_id: "modern_geometric".to_string(),
            active_density_id: "balanced".to_string(),
            original_css: None,
            original_css_path: None,
            active_copy_tone: "executive_crisp".to_string(),
            updated_at: "2026-12-13T18:00:00Z".to_string(),
            custom_tones: BTreeMap::new(),
            copy_variants: BTreeMap::from([(
                "original".to_string(),
                CachedCopyVariant {
                    tone_id: "original".to_string(),
                    source: "original".to_string(),
                    updated_at: "2026-12-13T18:00:00Z".to_string(),
                    slots: base,
                },
            )]),
        };
        let bytes_written = save_project_archive(&archive).unwrap();
        assert!(bytes_written < 2048);
        let loaded = load_project_archive(&archive.project_id).unwrap();
        assert_eq!(loaded.active_palette_id, "indigo_executive");
        assert_eq!(loaded.active_typography_id, "modern_geometric");
        assert_eq!(loaded.active_density_id, "balanced");
        let _ = fs::remove_file(get_archive_path(&archive.project_id));
    }

    #[test]
    fn composable_css_layers_palette_typography_density_and_reverts_verbatim() {
        let orig = "@tailwind base;\n@tailwind utilities;\n\n:root {\n  --background: 248 250 252;\n  --primary: 79 70 229;\n}\n";
        let full = compose_variant_css_from_original(orig, "clinical_emerald", "editorial_serif", "spacious");
        assert!(full.contains("--primary: 15 118 110;"));
        assert!(full.contains("--font-heading: 'Fraunces'"));
        assert!(full.contains("AXON_VARIANT_TYPOGRAPHY_START"));
        assert!(full.contains("--density-scale: 1.14;"));
        assert!(full.contains("AXON_VARIANT_DENSITY_START"));

        // Resetting palette alone preserves typography & density while restoring original primary color
        let partial_reset = compose_variant_css_from_original(orig, "original", "editorial_serif", "spacious");
        assert!(partial_reset.contains("--primary: 79 70 229;"));
        assert!(partial_reset.contains("AXON_VARIANT_TYPOGRAPHY_START"));
        assert!(partial_reset.contains("AXON_VARIANT_DENSITY_START"));

        // Resetting all three restores exact original string verbatim
        let reverted = compose_variant_css_from_original(orig, "original", "original", "original");
        assert_eq!(reverted, orig);
    }

    #[test]
    fn ux_archetypes_and_variant_studio_multipage_e2e_lifecycle() {
        // 1. Verify distinct domain recommendations across 4 core archetypes
        assert_eq!(recommend_copy_tone_for_project("VoltScope", "IoT hardware & edge telemetry cockpit", "IoT"), "technical_precision");
        assert_eq!(recommend_palette_for_project("VoltScope", "IoT hardware & edge telemetry cockpit", "IoT"), "obsidian_amber");
        assert_eq!(recommend_typography_for_project("VoltScope", "IoT hardware & edge telemetry cockpit", "IoT"), "technical_mono");
        assert_eq!(recommend_density_for_project("VoltScope", "IoT hardware & edge telemetry cockpit", "IoT"), "compact");

        assert_eq!(recommend_copy_tone_for_project("ArtisanStay", "Boutique ecommerce & hospitality rentals", "E-Commerce"), "warm_editorial");
        assert_eq!(recommend_palette_for_project("ArtisanStay", "Boutique ecommerce & hospitality rentals", "E-Commerce"), "editorial_terracotta");
        assert_eq!(recommend_typography_for_project("ArtisanStay", "Boutique ecommerce & hospitality rentals", "E-Commerce"), "editorial_serif");
        assert_eq!(recommend_density_for_project("ArtisanStay", "Boutique ecommerce & hospitality rentals", "E-Commerce"), "spacious");

        assert_eq!(recommend_copy_tone_for_project("PulseFlow", "B2B SaaS collaborative workspace", "SaaS"), "executive_crisp");
        assert_eq!(recommend_palette_for_project("PulseFlow", "B2B SaaS collaborative workspace", "SaaS"), "indigo_executive");
        assert_eq!(recommend_typography_for_project("PulseFlow", "B2B SaaS collaborative workspace", "SaaS"), "modern_geometric");
        assert_eq!(recommend_density_for_project("PulseFlow", "B2B SaaS collaborative workspace", "SaaS"), "balanced");

        assert_eq!(recommend_copy_tone_for_project("OpsAdmin", "Internal admin panel & CRUD utility", "Internal Tool"), "neutral_standard");
        assert_eq!(recommend_density_for_project("OpsAdmin", "Internal admin panel & CRUD utility", "Internal Tool"), "compact");

        // 2. End-to-end multi-page Variant Studio fixture lifecycle
        let tmp = std::env::temp_dir().join(format!("axiom_ux_e2e_{}", uuid::Uuid::new_v4()));
        for sub in ["src/app", "src/app/pricing", "src/app/about", "src/app/blog", "src/app/account"] {
            fs::create_dir_all(tmp.join(sub)).unwrap();
        }
        let orig_css = ":root {\n  --background: 248 250 252;\n  --primary: 79 70 229;\n}\n";
        fs::write(tmp.join("src/app/globals.css"), orig_css).unwrap();

        fs::write(
            tmp.join("src/app/page.tsx"),
            r#"export default function Home(){return(<main id="home-main"><h1 id="hero-h1" className="hero-title">Manage billing seamlessly</h1><a className="cta-link">View transparent pricing</a></main>);}"#,
        ).unwrap();
        fs::write(
            tmp.join("src/app/pricing/page.tsx"),
            r#"export default function Pricing(){return(<section><h2 id="price-h2">Flexible plans for every team</h2></section>);}"#,
        ).unwrap();
        fs::write(
            tmp.join("src/app/about/page.tsx"),
            r#"export default function About(){return(<section><p id="about-p">Founded to simplify local engineering workflows</p></section>);}"#,
        ).unwrap();
        fs::write(
            tmp.join("src/app/blog/page.tsx"),
            r#"export default function Blog(){return(<section><h3 id="blog-h3">Latest release engineering notes</h3></section>);}"#,
        ).unwrap();
        fs::write(
            tmp.join("src/app/account/page.tsx"),
            r#"export default function Account(){return(<section><button id="acct-save">Save account preferences</button></section>);}"#,
        ).unwrap();

        let (mode, orig_slots) = extract_project_copy_slots(&tmp);
        assert_eq!(mode, "jsx_slots");
        assert!(orig_slots.contains_key("src/app/page.tsx::id::hero-h1"));
        assert!(orig_slots.contains_key("src/app/pricing/page.tsx::id::price-h2"));
        assert!(orig_slots.contains_key("src/app/about/page.tsx::id::about-p"));
        assert!(orig_slots.contains_key("src/app/blog/page.tsx::id::blog-h3"));
        assert!(orig_slots.contains_key("src/app/account/page.tsx::id::acct-save"));

        // Apply Palette + Typography + Density cleanly over original CSS
        let composed = compose_variant_css_from_original(orig_css, "obsidian_amber", "technical_mono", "compact");
        fs::write(tmp.join("src/app/globals.css"), &composed).unwrap();
        assert!(composed.contains("--font-mono: 'JetBrains Mono'"));
        assert!(composed.contains("--density-scale: 0.88;"));

        // Apply neutral_standard variant across all pages, then mutate <a> -> <p> and insert banner
        let mut neutral_slots = orig_slots.clone();
        neutral_slots.insert("src/app/page.tsx::id::hero-h1".to_string(), "Billing Management Console".to_string());
        neutral_slots.insert("src/app/page.tsx::slot::0".to_string(), "Open Pricing Table".to_string());
        neutral_slots.insert("src/app/pricing/page.tsx::id::price-h2".to_string(), "Standard Plan Comparison".to_string());
        neutral_slots.insert("src/app/about/page.tsx::id::about-p".to_string(), "Local Engineering Platform Overview".to_string());
        neutral_slots.insert("src/app/blog/page.tsx::id::blog-h3".to_string(), "Release Changelog Archive".to_string());
        neutral_slots.insert("src/app/account/page.tsx::id::acct-save".to_string(), "Save Settings".to_string());

        let mut variants = BTreeMap::new();
        variants.insert("original".to_string(), CachedCopyVariant {
            tone_id: "original".to_string(),
            source: "original".to_string(),
            updated_at: "2026-12-14T16:00:00Z".to_string(),
            slots: orig_slots.clone(),
        });
        variants.insert("neutral_standard".to_string(), CachedCopyVariant {
            tone_id: "neutral_standard".to_string(),
            source: "manual".to_string(),
            updated_at: "2026-12-14T16:01:00Z".to_string(),
            slots: neutral_slots.clone(),
        });

        let (_, count1) = apply_jsx_slots_to_disk(&tmp, &neutral_slots, &variants).unwrap();
        assert_eq!(count1, orig_slots.len());

        // Mutate <a> -> <p> on home page and insert a new element before it
        fs::write(
            tmp.join("src/app/page.tsx"),
            r#"export default function Home(){return(<main id="home-main"><span className="tag">Updated</span><h1 id="hero-h1" className="hero-title">Billing Management Console</h1><p className="cta-link">Open Pricing Table</p></main>);}"#,
        ).unwrap();

        // Revert to original: <p> reverts cleanly back to original copy without touching <span className="tag">Updated</span> or changing IDs/classNames
        let (_, rev_count) = apply_jsx_slots_to_disk(&tmp, &orig_slots, &variants).unwrap();
        assert_eq!(rev_count, orig_slots.len());
        let restored_home = fs::read_to_string(tmp.join("src/app/page.tsx")).unwrap();
        assert!(restored_home.contains(r#"<span className="tag">Updated</span>"#));
        assert!(restored_home.contains(r#"<h1 id="hero-h1" className="hero-title">Manage billing seamlessly</h1>"#));
        assert!(restored_home.contains(r#"<p className="cta-link">View transparent pricing</p>"#));

        // Revert CSS verbatim
        let css_reverted = compose_variant_css_from_original(orig_css, "original", "original", "original");
        assert_eq!(css_reverted, orig_css);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn llm_service_intent_overrides_weighted_domain_and_avoids_hospitality_iot_trap() {
        // Offline weighted scoring MUST classify StayPulse Hospitality (even with "occupancy telemetry") as ecommerce
        assert_eq!(
            detect_domain_key(
                "StayPulse Hospitality & Revenue OS",
                "Enterprise multi-property hotel, resort, vacation rental reservations, guest CRM, housekeeping, and live occupancy telemetry",
                "Hospitality"
            ),
            "ecommerce"
        );
        // CryoLab Telemetry Studio MUST remain iot
        assert_eq!(
            detect_domain_key(
                "CryoLab Telemetry Studio",
                "Native Electron desktop workstation for laboratory cryogenics monitoring, sensor stream diagnostics, and calibration alerts",
                ""
            ),
            "iot"
        );

        // .axiom/service_intent.json domainKey MUST override offline heuristics cleanly
        let tmp = std::env::temp_dir().join(format!("axiom_dom_intent_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(tmp.join(".axiom")).unwrap();
        fs::write(
            tmp.join(".axiom/service_intent.json"),
            r#"{"includePricing":true,"includeBlog":false,"domainKey":"ecommerce","domainRationale":"Hospitality bookings platform","decidedBy":"test"}"#,
        ).unwrap();
        assert_eq!(
            resolve_project_domain_key(Some(&tmp), "Generic App", "live sensor stream telemetry", ""),
            "ecommerce"
        );
        let _ = fs::remove_dir_all(&tmp);
    }
}
