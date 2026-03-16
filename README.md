# PhotoRename - AI-Powered Photo Renaming Tool

A cross-platform desktop application that intelligently renames photos using AI image analysis, GPS location data, EXIF metadata, and user-customizable naming templates.

## Features

- **AI Image Captioning** — Uses Google Gemini Flash to generate descriptive filenames from photo content
- **EXIF Metadata** — Extracts date, camera, lens, aperture, ISO, shutter speed
- **GPS Reverse Geocoding** — Offline city/country resolution from GPS coordinates (~20MB bundled database)
- **Custom Templates** — User-defined naming patterns: `{date}_{location}_{description}.{ext}`
- **Batch Processing** — Handle dozens to thousands of photos at once
- **Preview & Undo** — Review proposed renames before applying, with full undo support
- **All Formats** — JPEG, PNG, HEIC, TIFF, WebP, RAW (CR2, NEF, ARW, and more)

## Tech Stack

- **Desktop:** Tauri v2 (Rust backend + system webview)
- **Frontend:** React + TypeScript + Vite + Tailwind CSS
- **State:** Zustand
- **AI:** Google Gemini Flash API (proxied via Supabase Edge Function)
- **Backend:** Supabase (Auth + PostgreSQL + Edge Functions)
- **Payments:** Paddle (Merchant of Record)
- **EXIF:** ExifTool (bundled as sidecar)
- **Geocoding:** SQLite + GeoNames R-tree index

## Monetization

- **Freemium:** 100 free renames
- **Paid:** $2.50 per 1,000 additional renames
- **Refund policy:** Up to 2 refunds per account

## Distribution

- Direct sales via Gumroad/Paddle
- Microsoft Store
- Mac App Store

## Development

### Prerequisites

- [Rust](https://rustup.rs/) (1.70+)
- [Node.js](https://nodejs.org/) (18+)
- npm

### Setup

```bash
npm install
npm run tauri dev
```

### Build

```bash
npm run tauri build
```

## Architecture

```
photo-rename/
├── src-tauri/           # Rust backend (Tauri commands, services, models)
│   ├── src/commands/    # EXIF, rename, thumbnail, geocode, filesystem
│   ├── src/services/    # AI caption, auth, usage, license
│   ├── src/models/      # Photo, template, rename plan data structures
│   └── src/db/          # GeoNames SQLite queries
├── src/                 # React frontend
│   ├── components/      # UI components (PhotoGrid, TemplateEditor, Auth, etc.)
│   ├── hooks/           # Custom React hooks
│   ├── lib/             # Tauri command wrappers, template engine, Supabase client
│   ├── stores/          # Zustand state stores
│   └── types/           # TypeScript type definitions
└── supabase/            # Backend (migrations, edge functions)
```

## License

Proprietary - All Rights Reserved
