# Technical Decisions

## Sprint 01

### TD-001: SQLite as Default Database
- **Decision**: Use SQLite as primary database, with SeaORM abstraction for PostgreSQL switchability
- **Rationale**: Single-tenant tool, no concurrent multi-user load initially, simpler deployment
- **Status**: Active

### TD-002: UUID Primary Keys
- **Decision**: Use UUID v4 for all primary keys
- **Rationale**: No sequential ID guessing, safe for distributed scenarios, SeaORM native support
- **Status**: Active

### TD-003: rust_decimal for Money
- **Decision**: Use `rust_decimal` for all monetary amounts, never floating point
- **Rationale**: Exact decimal arithmetic required for accounting, Swiss tax compliance
- **Status**: Active

### TD-004: JWT Authentication with Refresh Tokens
- **Decision**: JWT access tokens (15min) + refresh tokens (7 days), argon2 password hashing
- **Rationale**: Stateless auth, no session store needed, argon2 is memory-hard (resists GPU attacks)
- **Status**: Active

## Sprint 03

### TD-005: Invoice Number Format RE-YYYY-NNN
- **Decision**: Auto-increment per year, assigned on send (not create)
- **Rationale**: Swiss convention, numbers only assigned to finalized invoices, no gaps in draft state
- **Status**: Active

### TD-006: Service/Workflow Split Pattern
- **Decision**: Split complex domains into `*_service.rs` (CRUD) + `*_workflow.rs` (state transitions)
- **Rationale**: Keeps files under 300-line limit, separates concerns (data vs business logic)
- **Applied to**: invoices, documents
- **Status**: Active

## Sprint 04

### TD-007: Custom ContentEditable Editor (No TipTap/ProseMirror)
- **Decision**: Build WYSIWYG editor from scratch using contentEditable
- **Rationale**: Full control over A4 pagination, block-first architecture, no library limitations for Swiss document standards
- **Status**: Active

### TD-008: Browser Print for Document PDF
- **Decision**: Use CSS @page and browser print for document PDFs
- **Rationale**: Same pagination algorithm as editor, WYSIWYG = PDF, no server-side rendering needed for documents
- **Status**: Active (documents only; invoices use server-side printpdf)

## Sprint 06

### TD-009: typst-as-lib for Invoice PDF (Not printpdf)
- **Decision**: Use `typst-as-lib` 0.15 + `typst-pdf` 0.14 for server-side invoice PDF generation
- **Rationale**: printpdf 0.9's `from_html` is experimental and produces garbled output (overlapping text, no table layout). typst-as-lib provides professional typography, native table support, and template-based approach. Typst's embedded fonts (Noto Sans) ensure consistent rendering across systems.
- **Alternative rejected**: `printpdf` — from_html is broken for production use, manual coordinate-based rendering too tedious for tables
- **Status**: Active

### TD-010: SCOR Reference (Not QRR) for Swiss QR-Bill
- **Decision**: Use SCOR (ISO 11649 creditor reference) with standard IBAN, not QRR with QR-IBAN
- **Rationale**: SCOR works with regular IBAN (no special QR-IBAN needed from bank), simpler setup for small GmbH, ISO standard
- **Status**: Active

### TD-011: lettre 0.11 for SMTP Email
- **Decision**: Use `lettre` 0.11 with `tokio1-rustls-tls` for email sending
- **Rationale**: Most mature Rust SMTP library, async tokio support, TLS/STARTTLS, attachment support
- **Status**: Active

### TD-012: Structured Addresses Only (Type S) for QR-Bill
- **Decision**: Only support Type S (structured) addresses in QR-bill, not Type K (combined)
- **Rationale**: SIX spec v2.3 (Nov 2025) deprecated Type K, banks will reject after Sept 2026, no need to support legacy format
- **Status**: Active

### TD-013: CSV Export via Query Parameter
- **Decision**: Reuse existing list endpoints with `?format=csv` instead of separate export endpoints
- **Rationale**: DRY — same filtering/sorting logic, no duplicate endpoints, CSV response detected by format parameter
- **Status**: Active

## Sprint 08

### TD-014: Unified Expense System (Single Expenses + Expense Reports)
- **Decision**: Merge single expenses and expense reports into one module with `expense_type` field (single/report). Single = vendor bills (AP), Report = employee reimbursements with 7-category grid.
- **Rationale**: Avoids duplicate modules, same approval/payment workflow, unified reporting. expense_lines table adds multi-line support for reports without breaking existing single-expense flow.
- **Status**: Active

### TD-015: Spreadsheet-Style Journal Grid (Banana Accounting Style)
- **Decision**: Full-page journal entry form with spreadsheet-like grid. Type account numbers directly with autocomplete, Tab between cells, keyboard-first navigation.
- **Rationale**: Swiss accountants expect Banana Accounting-style UX. Dialog-based entry is too limiting for double-entry bookkeeping. Account number autocomplete reduces errors.
- **Status**: Active

### TD-016: Abstract File Storage (StorageTrait)
- **Decision**: `StorageService` trait with `LocalStorage` (default, `./data/uploads/`) and `S3Storage` implementations. All file uploads (journal attachments, expense receipts) use this abstraction.
- **Rationale**: Swiss audit compliance requires 10-year document retention. Abstraction allows starting with local storage and migrating to S3 without code changes. Digital archiving legal since Jan 2025 under revised OlICo.
- **Status**: Active

### TD-017: Default Account Configuration
- **Decision**: `default_accounts` table with Swiss KMU defaults (AR=1100, AP=2000, Revenue=3200, etc.). Extended by TD-099: until then only the revenue and exchange accounts were really used.
- **Rationale**: Eliminates hardcoded account references, allows customization per company, Swiss KMU Kontenrahmen defaults out-of-the-box.
- **Status**: Active

## Sprint 09

### TD-018: Convention-Based Account Grouping for Swiss KMU
- **Decision**: Group accounts by number ranges (Swiss KMU Kontenrahmen) for Jahresrechnung. Jurisdiction-scoped module (`ch_account_groups.rs`), future DE adds `de_account_groups.rs`.
- **Rationale**: Swiss annual report requires accounts grouped by Bilanz/Erfolgsrechnung categories per OR Art. 959a/959b. Number-range grouping matches KMU Kontenrahmen convention.
- **Status**: Active

### TD-019: Shareholders as Separate Table
- **Decision**: `shareholders` table with 1-to-many relationship (multiple Gesellschafter per company), CRUD, used in Anhang and Antrag.
- **Rationale**: Shareholder data is needed in multiple places (Anhang §2, Antrag signature), separate table avoids duplication and allows independent management.
- **Status**: Active

### TD-020: Annual Report Notes as Section-Keyed JSON
- **Decision**: `annual_report_notes` table with `fiscal_year_id + section_key` unique constraint. 8 sections with different data shapes, independent editing per section.
- **Rationale**: Each Anhang section has different structure (freetext, tables, FX rates). JSON content per section allows flexible storage without rigid schema per note type.
- **Status**: Active

### TD-021: Annual Report PDF via Split Typst Modules
- **Decision**: Split annual report PDF generation across 6 helper files (cover, balance_sheet, income_statement, notes, proposal + main entry point) to stay under 300-line limit per file.
- **Rationale**: Annual report PDF is complex (~8 pages, multiple sections). Single file would exceed 300-line limit. Each helper exports `fn render() -> String` returning Typst markup.
- **Status**: Active

## Sprint 10

### TD-022: src-tauri as Separate Rust Project
- **Decision**: Place Tauri at `/src-tauri/` outside the backend workspace, referencing backend crates via `path` dependencies.
- **Rationale**: Tauri CLI expects this layout. Keeps backend workspace clean while allowing Tauri to reuse all backend crates.
- **Status**: Active

### TD-023: Embedded Axum on Localhost
- **Decision**: Spawn real Axum server on `127.0.0.1:0` (OS-assigned port) inside Tauri's `setup()` hook. Frontend connects via HTTP.
- **Rationale**: Zero API changes needed. Same code path for web and desktop. Port 0 avoids conflicts.
- **Status**: Active

### TD-024: Platform Detection
- **Decision**: Frontend detects desktop mode via `window.__TAURI_INTERNALS__`. All platform-specific behavior gated behind `isTauri()` check.
- **Rationale**: Simple, reliable detection. No build-time flags needed. Same frontend bundle works in both modes.
- **Status**: Active

### TD-025: Command Palette
- **Decision**: Cmd+K/Ctrl+K command palette using cmdk + shadcn CommandDialog. Central navigation registry shared by sidebar, palette, and role filtering.
- **Rationale**: Standard UX pattern. Replaces deep sidebar navigation. German + English fuzzy search keywords.
- **Status**: Active

### TD-026: Settings Hub Page
- **Decision**: Move all 17 settings items out of sidebar into card-grid Settings page. Sidebar shows gear icon link.
- **Rationale**: Reduces sidebar from 37 to ~14 items (62% reduction). Settings are rarely accessed, don't need sidebar space.
- **Status**: Active

### TD-027: Adaptive Visual Style
- **Decision**: Use native vibrancy (macOS NSVisualEffectMaterial::Sidebar, Windows 11 Mica), fallback to solid theme on unsupported platforms.
- **Rationale**: Native look and feel where available. CSS glassmorphism as graceful fallback.
- **Status**: Active

### TD-028: Cross-Platform Builds
- **Decision**: Target macOS (DMG), Windows (NSIS), Linux (AppImage/deb) via GitHub Actions with tauri-apps/tauri-action.
- **Rationale**: Single CI workflow produces installers for all platforms on tag push.
- **Status**: Active

## Sprint 11

### TD-029: Four-Language Domain Standard (en/de/fr/it)
- **Decision**: Standardize all language-aware entities and outputs on `en`, `de`, `fr`, `it`, with normalization and strict fallback.
- **Rationale**: Swiss SMEs require multilingual customer-facing output and UI consistency; a fixed language set keeps maintenance and template coverage manageable.
- **Status**: Active

### TD-030: Language Resolution Precedence
- **Decision**: Use deterministic fallback chains:
  - UI (authenticated): `user.profile.language -> localStorage -> browser language -> en`
  - UI (logged out): `localStorage -> browser language -> en`
  - Invoices/Documents output: `explicit document/invoice language -> project language -> contact language -> company ui_language -> en`
- **Rationale**: Prevents ambiguous language behavior and guarantees a valid language for every render/export/email path.
- **Status**: Active

### TD-031: Profile-Centric Preferences and Avatar
- **Decision**: Persist user language and avatar in `users` (`language`, `avatar_url`) and expose profile endpoints under `/api/v1/auth/me` (`GET/PUT`, `/language`, `/avatar`).
- **Rationale**: User-specific preferences must follow the account across sessions/devices; avatar is part of common profile identity.
- **Status**: Active

### TD-032: Domain-Keyed I18n Catalog + Settings-Aware Formatting
- **Decision**: Localize UI by stable domain keys (`dashboard.*`, `invoices.*`, `recurring.*`, `invoice_form.*`, `invoice_dialogs.*`, `documents.*`) with complete `en/de/fr/it` dictionaries, and format visible dates via `company_settings.date_format`.
- **Rationale**: Key-based catalogs keep translations maintainable at scale; domain grouping reduces collisions and improves discoverability. Applying settings-aware date formatting avoids locale mismatches in list/detail views.
- **Status**: Active

### TD-033: N:M Contact Relationships
- **Decision**: `contact_relationships` junction table linking person contacts to organization contacts with role, position, department, is_primary fields. Coexists with legacy `contact_persons` for simple quick-add UX.
- **Rationale**: Data imports show persons exist both as standalone contacts AND as Kontaktperson under companies (N:M pattern). Junction table supports real-world relationships without breaking existing 1:N contact_persons.
- **Status**: Active

### TD-034: Single-Table WBS Hierarchy
- **Decision**: `project_items` with `item_type` discriminator (phase/work_package/task) and self-referencing `parent_id`. Supports all 3 granularity levels with one table.
- **Rationale**: Business logic validates nesting (phase > work_package > task). Single table simplifies queries and avoids joins across separate phase/WP/task tables. In-memory tree building from flat DB results.
- **Status**: Active

### TD-035: Rate Function Abstraction
- **Decision**: `rate_functions` define billing categories with default rates. `project_members` reference a function and optionally override rate. Three-tier fallback: user-project rate > function rate > project default.
- **Rationale**: Separates billing role definitions from per-project assignments. Allows reuse across projects while permitting project-specific overrides.
- **Status**: Active

### TD-036: Soft & Hard Budgets
- **Decision**: Projects support `soft_budget` (warning threshold) and `hard_budget` (limit) for both hours and amount. Per-phase and per-work-package budgets via `project_items.budget_hours/budget_amount`.
- **Rationale**: Two-tier budgets match common project management practice. Soft budget triggers warnings, hard budget enforces limits. Granular budgets on WBS items enable detailed tracking.
- **Status**: Active

### TD-037: Timesheet Approval Workflow
- **Decision**: Separate `timesheets` table with draft/submitted/approved/locked status. Groups time entries by user + period. Locked timesheets prevent retroactive edits.
- **Rationale**: Follows TD-006 service/workflow split. Approval workflow ensures time entry integrity for billing and payroll. Lock mechanism prevents post-approval changes.
- **Status**: Active

## Sprint 12

### TD-038: Employee as Separate Entity from User
- **Decision**: `employees` table separate from `users`, with optional `user_id` FK. Not all employees need system login.
- **Rationale**: Payroll data (AHV, salary, bank details) is distinct from auth data. Employees may be external staff without system access.
- **Status**: Active

### TD-039: Payroll Settings as Singleton Table
- **Decision**: `payroll_settings` singleton table (like `company_settings`) with Swiss 2025 default rates for AHV/IV/EO, ALV, BVG, NBU, BU, KTG, FAK.
- **Rationale**: Rates change annually; singleton allows admin updates without code changes. Seeded with 2025 Swiss rates.
- **Status**: Active

### TD-040: BVG Age-Based Rate Selection
- **Decision**: BVG contribution rate selected by employee age at payroll run date: 7% (25-34), 10% (35-44), 15% (45-54), 18% (55-65). Coordinated salary = gross annual - coordination deduction.
- **Rationale**: Swiss BVG law mandates age-based rates. Calculation uses DOB from employee record.
- **Status**: Active

### TD-041: pain.001 via quick-xml
- **Decision**: Generate Swiss `pain.001.001.09.ch.03` XML using `quick-xml` crate for salary payment file export.
- **Rationale**: No Swiss-specific Rust crate exists for the ch.03 variant. quick-xml provides fast, correct XML serialization.
- **Status**: Active

### TD-042: Lohnausweis via Typst
- **Decision**: Generate ESTV Formular 11 (Lohnausweis) PDF using `typst-as-lib`, same pipeline as invoice and annual report PDFs.
- **Rationale**: Consistent PDF generation stack. Typst handles complex form layouts with tables and fields.
- **Status**: Active

## Sprint 13

### TD-043: Invoicing Method as Project-Level Discriminator
- **Decision**: `invoicing_method` enum on projects: `hourly`, `fixed_price`, `flat_rate`, `non_billable`. Drives budget display, time entry billing behavior, and invoice creation flow.
- **Rationale**: Different project types require different billing logic. Discriminator at project level keeps time entries and invoices simple while enabling method-specific behavior in services.
- **Status**: Active

### TD-044: Time Entry Status Workflow
- **Decision**: Time entries follow `pending` → `in_progress` → `done` → `invoiced` → `closed` workflow with separate `billable` boolean. Follows TD-006 service/workflow split via `time_entry_workflow.rs`.
- **Rationale**: Separates billing eligibility (`billable`) from lifecycle status. Only `done` + `billable=true` entries can be invoiced. Workflow enforces valid transitions, preventing invalid state changes.
- **Status**: Active

### TD-045: Time Rounding on Invoice Import
- **Decision**: Per-project `rounding_method` (up/down/nearest) + `rounding_factor_minutes` (5/10/15/30/60). Applied server-side when creating invoices from time entries.
- **Rationale**: Common accounting tools support time rounding per project. Rounding at invoice creation (not entry creation) preserves original tracking data while producing clean billing.
- **Status**: Active

### TD-046: Project Number Auto-Assignment
- **Decision**: Company settings control auto-assignment: `project_number_auto`, `project_number_prefix`, `project_number_restart_yearly`, `project_number_start`, `project_number_min_length`. Pattern: `{prefix}{zero-padded number}` or `{prefix}{year}-{number}`.
- **Rationale**: Legacy systems auto-assign project numbers. Settings-based approach allows customization without code changes. Restart-yearly option supports annual numbering schemes.
- **Status**: Active

### TD-047: Project Sub-Statuses
- **Decision**: Configurable `project_sub_statuses` table with name, sort_order, color, is_active. Seeded with 8 defaults (Acquisition, Tender, Lost, Preparation, In Progress, Final Stage, Documentation, Delivery). Projects reference via nullable `sub_status_id` FK.
- **Rationale**: Common accounting software has fixed sub-statuses; configurable table allows customization while providing familiar defaults.
- **Status**: Active

## Sprint 14

### TD-048: Setup-First Architecture
- **Decision**: App detects first-run state via `GET /api/v1/setup/status` (checks if any users exist). If no users, frontend redirects to `/setup` wizard. Setup endpoint is public (no auth), guarded by "no users exist" check. Swiss KMU chart of accounts remains always seeded in migration (not wizard-configurable). Product branding stays "Maravilla Konto"; company name is dynamic.
- **Rationale**: Clean separation between generic seed data (chart of accounts, VAT rates, roles) and company-specific data (admin user, company settings, shareholders). Setup endpoint is safe because it rejects requests once any user exists.
- **Status**: Active

### TD-049: Migration-Based Seed Cleanup
- **Decision**: Add new migration `000078` to remove company-specific seeds rather than modifying existing migrations. Deletes seed admin user, shareholders, and renames company-specific bank accounts to generic names.
- **Rationale**: Never modify already-run migrations. New migration is safe for both fresh installs (seed created by 000006 then removed by 000078) and existing databases (only removes exact seed values).
- **Status**: Active

## Sprint 15

### TD-050: Consolidate contact_persons → contact_relationships
- **Decision**: Migrate all contact_persons into contacts table (as person-category contacts) + contact_relationships (N:M links). Migration 000081 creates person contacts with 'cp-' prefixed IDs and updates invoice/project FKs. Legacy contact_persons table kept as safety net.
- **Rationale**: Single source of truth for all people. N:M relationships support real-world scenarios (one person at multiple companies). Eliminates dual lookup paths.
- **Status**: Active

### TD-051: Country-Based VAT Auto-Detection
- **Decision**: `vat_mode` field on contacts (auto|normal|reverse_charge|export_exempt). Auto-detection: CH → normal, EU-27 → reverse_charge, other → export_exempt. Manual override always takes precedence. Seeded VAT rates: "Reverse Charge 0%" (vat-rc0) and "Export Exempt 0%" (vat-ex0) with `vat_category` discriminator.
- **Rationale**: Swiss companies must apply different VAT treatment for domestic, EU (reverse charge), and non-EU (export exempt) sales. Auto-detection reduces manual errors while allowing overrides.
- **Status**: Active

### TD-052: Miller Columns Contact Browser
- **Decision**: Replace flat contact table with two-panel Miller Columns layout. Left panel: searchable/filterable contact list. Right panel: persons linked to selected company via contact_relationships.
- **Rationale**: Company→person hierarchy is the natural mental model for B2B contacts. Miller Columns provide progressive disclosure without deep navigation.
- **Status**: Active

### TD-053: ContactPicker Reusable Combobox
- **Decision**: cmdk-based combobox replacing Select dropdowns in InvoiceForm and ProjectEditDialog. Shows companies and individuals with type icons. Company selection optionally shows person sub-picker from relationships.
- **Rationale**: Standard Select dropdowns don't scale beyond ~50 contacts. Combobox with search is the standard pattern for entity pickers. cmdk already in deps from command palette.
- **Status**: Active

## Sprint 16

### TD-054: Customer Number Auto-Assignment
- **Decision**: Configurable auto-assignment for contact customer numbers, reusing TD-046 project number pattern. Settings: `customer_number_auto`, `customer_number_prefix` (default "K-"), `customer_number_start`, `customer_number_min_length`, `customer_number_restart_yearly`. Backfill migration (M087) copies legacy import ID as zero-padded 6-digit customer number.
- **Rationale**: Invoices need a customer reference number. Configurable numbering matches project number pattern and allows customization. Backfill preserves continuity for existing contacts.
- **Status**: Active

### TD-055: Employee Number Auto-Assignment
- **Decision**: Configurable auto-assignment for employee personnel numbers, same pattern as TD-054. Settings: `employee_number_auto`, `employee_number_prefix` (default "M-"), `employee_number_start`, `employee_number_min_length`, `employee_number_restart_yearly`.
- **Rationale**: Personnel numbers are standard in Swiss HR/payroll. Reuses proven auto-numbering pattern from projects and contacts.
- **Status**: Active

### TD-056: Bidirectional Employee-User Link
- **Decision**: `employee_id` FK on `users` table + existing `user_id` FK on `employees` table. Employee creation optionally provisions a user account with temp password (argon2 hashed). `EmployeeUserLinkService` handles provisioning, linking, and unlinking.
- **Rationale**: Bidirectional link enables lookups in both directions. Temp password provisioning streamlines onboarding. Not all employees need system access, so linking remains optional.
- **Status**: Active

### TD-057: Project Owner via Employee FK
- **Decision**: `owner_id` FK on `projects` referencing `employees` table (not `users`). Owner displayed in ProjectEditDialog via employee dropdown.
- **Rationale**: Project ownership is a business role, not a system access role. Using employee FK allows assigning ownership to staff who may not have system accounts.
- **Status**: Active

## Sprint 17

### TD-058: Markdown as Internal Rich Text Format
- **Decision**: Store all description/notes fields as Markdown. Convert existing HTML (from legacy imports) to Markdown via migration M088. Frontend uses TipTap WYSIWYG editor, backend converts Markdown to Typst markup for PDFs.
- **Rationale**: Markdown is human-readable in raw form, lightweight, well-supported. Avoids HTML sanitization complexity. Clean separation: storage (Markdown) -> display (HTML via frontend) -> PDF (Typst markup via backend).
- **Status**: Active

### TD-059: TipTap Inline Editor for Markdown Fields
- **Decision**: Use TipTap 3.20 with `@tiptap/starter-kit` + `tiptap-markdown` for inline WYSIWYG editing. Bubble menu on selection (bold, italic, bullet/ordered list). Outputs Markdown. `minimal` mode for single-line contexts (invoice line descriptions).
- **Rationale**: TipTap is the most mature headless rich text editor for React. Bubble menu provides formatting without permanent toolbar. Separate from existing block-based document editor (TD-007).
- **Status**: Active

### TD-061: macOS Code Signing & Notarization
- **Decision**: Add Apple Developer ID code signing and notarization to the GitHub Actions release workflow. Certificate installed into temporary keychain on runner; Tauri picks up signing identity and notarization credentials from env vars.
- **Rationale**: Without signing, macOS Gatekeeper blocks the DMG. Notarization is required for apps distributed outside the App Store since macOS 10.15.
- **Status**: Active (requires Apple Developer Program enrollment and GitHub secrets setup)

### TD-060: HTML-to-Markdown Data Migration
- **Decision**: Migration M088 converts HTML content in 13 columns across 10 tables to Markdown. Inline conversion (no external crate) handles `<br>`, `<ul>/<li>`, `<strong>`, `<em>`, `<p>` — all patterns found in legacy HTML imports. Only processes rows containing HTML tags.
- **Rationale**: One-time migration keeps data clean. Idempotent: plain text passes through unchanged.
- **Status**: Active

## Sprint 18

### TD-062: Encryption at Rest (SQLCipher + AES-GCM uploads)
- **Decision**: Encrypt all data at rest with a single 32-byte Data Encryption Key (DEK). The SQLite database is encrypted with **SQLCipher** (AES-256, page-level) by forcing `libsqlite3-sys` to `bundled-sqlcipher-vendored-openssl` (version-matched to sqlx 0.8.6 → libsqlite3-sys 0.30.1, feature-unified) and applying the raw-key `PRAGMA key = "x'<hex>'"` via a sqlx pool handed to SeaORM with `SqlxSqliteConnector::from_sqlx_sqlite_pool`. Uploaded files are encrypted with **AES-256-GCM** via an `EncryptedStorage` decorator over `StorageService`. The JWT secret moves from `secret.key` into the OS keychain. New crate `konto-crypto` owns all primitives.
- **Rationale**: Swiss accounting data (10-year retention) must be protected against device/disk/backup theft. SQLCipher is transparent below the ORM (zero entity/query changes). One DEK keeps DB + files + secret consistent.
- **Status**: Active

### TD-063: Portable Key Provider (keychain + env + master password)
- **Decision**: `KeyResolver` resolves the DEK from a chain: `KONTO_MASTER_KEY` env var (server/Docker/K8s secret) → OS keychain (desktop, via `keyring`) → first-run generate-into-keychain. Optionally the DEK is wrapped by an **Argon2id**-derived key from a user master password; the wrapped blob + KDF params live in `keystore.json` (no plaintext key on disk). `keystore.json` records the active mode (`keychain` | `password`); env mode is implicit. DEK indirection means changing the password only re-wraps the DEK, never re-encrypts the DB.
- **Rationale**: Same code path works on desktop (transparent keychain) and server (injected env secret), matching how `DATABASE_URL`/`JWT_SECRET` are supplied. Master password adds zero-knowledge protection for users who want it, without forcing the forgotten-password data-loss risk on everyone. On PostgreSQL the SQLCipher layer is N/A (handled by server/infra TDE); uploads/secret encryption stays portable.
- **Status**: Active

### TD-064: Master-Password Unlock Ordering (Tauri)
- **Decision**: In password mode the embedded Axum server is **not** started at `setup()`. `server::init` returns `Locked`; the React `UnlockGate` (rendered before `AppRoutes`) calls the `crypto_unlock` command, which resolves the DEK and starts the server, then reloads the webview so the API client picks up the port. Enable/change/disable password are Tauri commands surfaced on a Settings → Security page. No `window.prompt` is used (forbidden in WKWebView).
- **Rationale**: The server cannot open the DB without the key, so unlock must precede server start. Keeping the gate in the main window (vs. a separate native prompt window) avoids capability-scoping pitfalls and reuses the i18n/UI stack.
- **Status**: Active

### TD-065: Transparent One-Time Migration of Existing Plaintext Data
- **Decision**: On first encrypted launch, an existing plaintext `maravilla.db` is detected by its `SQLite format 3\0` header and converted in place via SQLCipher `sqlcipher_export` into a temp file that is **verified to open under the key before** atomically replacing the original. No plaintext backup is retained and stale plaintext `-wal`/`-shm` sidecars are deleted. Existing plaintext uploads are re-encrypted by an idempotent directory walk (already-encrypted files authenticate and are skipped); on download, content that fails authentication is treated as legacy plaintext and returned as-is.
- **Rationale**: Beta users already have plaintext databases/files; the upgrade must be seamless and must not leave a plaintext copy on disk (which would defeat the feature). Verify-before-replace prevents data loss if export fails.
- **Status**: Active

### TD-066: Migrations Must Be Re-runnable; Boot Must Never Panic

- **Decision**: Two rules, both forced by the v0.1.0-beta.7 boot crash.
  (1) Every migration is written to tolerate re-running over its own partial
  output — guard `ADD COLUMN`/`DROP COLUMN` with `has_column`, clear seed rows
  before re-inserting, and never abort a migration over unmappable *data* when
  the column is nullable (log and leave it unset instead).
  (2) Nothing inside Tauri's `setup()` may panic. `server::init`,
  `start_with_dek` and `startup::build_state` all return `Result`; failures are
  recorded in a `BOOT_ERROR` cell, surfaced through `crypto_status().bootError`,
  and rendered by `UnlockGate` as an error screen.
- **Rationale**: SQLite commits DDL statement by statement and sea-orm only
  records a migration once `up` returns `Ok`, so a migration that fails partway
  leaves its finished statements behind and is retried from the top forever. In
  beta.7, `m20240101_000089` added `projects.currency_id`, then aborted on a
  project whose free-text currency was `€`; every later launch died on
  `duplicate column name: currency_id`. Because `setup()` runs from
  `applicationDidFinishLaunching`, the panic could not unwind across the
  Objective-C frame and aborted the process — no window, no message, only a
  crash report. A user whose app cannot boot also cannot fix the data the
  migration is complaining about, so a data-quality problem must never be fatal.
- **Status**: Active (regression tests in `konto-migration/tests/migrations.rs`)

## Sprint 19

### TD-067: Apache-2.0 Licence
- **Decision**: Relicense from MIT to Apache-2.0. Releases up to v0.1.0-beta.8 stay MIT.
- **Rationale**: Adds an explicit patent grant and states that the licence grants no trademark rights, which matters for a product that is also offered hosted.
- **Status**: Active

### TD-068: Signed VAT Report, Schema-Valid eCH-0217
- **Decision**: The VAT report nets debit against credit per rate. Lines on asset and expense accounts count as input tax, 4xxx as Ziffer 400 and the rest as Ziffer 405. The XML follows eCH-0217 2.0.0 and is refused when turnover after deductions differs from the ledger. With the net tax rate method, 0% supplies are not part of the taxed base.
- **Rationale**: Adding debit and credit made credit notes increase the VAT owed, and the former XML used elements that do not exist in the schema.
- **Not covered yet**: two net tax rates, reporting on cash received.
- **Status**: Active

### TD-069: A Reversal and Its Original Are Both `reversed`
- **Decision**: `reverse_entry` marks the reversal `reversed` too. Migration 000093 does the same for old reversals, except posted ones in closed fiscal years.
- **Rationale**: Reports read `posted` only, so the original was already gone; a reversal left as draft and posted later subtracted the amount twice.
- **Status**: Active

### TD-070: Document Numbers Continue After the Highest
- **Decision**: Next number is the highest used plus one, assigned under a lock, with a unique index as backstop (skipped if duplicates already exist).
- **Rationale**: Counting rows repeats a number once an earlier one is missing.
- **Status**: Active

### TD-071: Roles Are Enforced by a Route Table, Denied by Default
- **Decision**: `konto-server/src/access.rs` lists every route under an `Area`; `konto-core/src/auth/rbac.rs` says which role may read or write an area. Employees reach only the routes in `EMPLOYEE_ROUTES`, and their handlers check that the record is their own (`Claims::require_own`, which answers "not found"). A route missing from the table is refused to everybody but admins and fails a test.
- **Role lookup**: each request reads the user's role and active flag from the database, so a changed role or a deactivated account applies at once instead of when the token expires.
- **Payslips**: everybody can open their own approved payslips through `employees.user_id` (TD-056). Accountants see payroll runs, not payslips, personnel files or salary certificates.
- **Timesheets**: only an admin can approve their own.
- **Uploads**: `/uploads` serves the logo and avatars only. Receipts need a login (`GET /expenses/{id}/receipt`).
- **Status**: Active (tests in `konto-server/tests/roles`)

### TD-072: Payroll Rates per Calendar Year
- **Decision**: `payroll_settings` holds one set per year and a run, its recalculation and its payslips use the set of the run's own year. There is no fallback: a year without a set is refused with a message that says where to add it. A new year copies the nearest earlier one. Migration 000095 creates 2025 and 2027 (and any other year that already has runs) from the existing set and changes only the four statutory BVG amounts, only where the standard amount was in use, so company rates and a plan's own coordination deduction stay. The bank account and clearing number are shared by all years.
- **2027 figures**, each confirmed at a federal source:
  - BVG entry threshold 23,040, coordination deduction 26,880, minimum coordinated salary 3,840, upper limit 92,160 (so at most 65,280 coordinated): [BSV, amounts valid from 1.1.2027](https://www.bsv.admin.ch/dam/de/sd-web/7b0mzel2zpRw/d_neue-Betraege-2027_bf.pdf), [AS 2026 547](https://www.fedlex.admin.ch/eli/oc/2026/547/de), [AHV/IV leaflet 1.2027](https://www.ahv-iv.ch/p/1.2027.d).
  - UVG maximum 148,200, unchanged: [UVV Art. 22](https://www.fedlex.admin.ch/eli/cc/1983/38_38_38/de).
  - AHV 8.7% + IV 1.4% + EO 0.5% = 10.6%, unchanged: [AHVG Art. 5 and 13](https://www.fedlex.admin.ch/eli/cc/63/837_843_843/de), [IVG Art. 3](https://www.fedlex.admin.ch/eli/cc/1959/827_857_845/de), [EOV Art. 36](https://www.fedlex.admin.ch/eli/cc/2005/187/de).
  - ALV 2.2% up to the UVG maximum, unchanged: [AVIG Art. 3](https://www.fedlex.admin.ch/eli/cc/1982/2184_2184_2184/de), [leaflet 2.08](https://www.ahv-iv.ch/p/2.08.d).
- **Calculation fixes**: BVG age is calendar year minus year of birth; a salary equal to the threshold is not insured; nothing is deducted for BVG before the year of the 18th birthday or after the month of the 65th, for ALV after that month, or for AHV/ALV/FAK before the year of the 18th birthday; the BVG/UVG/KTG switches of an employee count; a run contains only people employed in its month.
- **Not covered yet**: part months for joiners and leavers, 13th salary, the AHV allowance for pensioners, the transitional reference age of women born 1961 to 1963.
- **Rationale**: One editable row meant that entering the 2027 amounts changed every reprinted or recalculated 2026 payslip.
- **Status**: Active

### TD-073: Supplier Payment File, Schema-Valid pain.001
- **Decision**: One writer (`pain_001_xml.rs`) produces pain.001.001.09.ch.03 for payroll and for approved, unpaid expenses (supplier bills and employee reports). It checks every payment first and refuses the file, naming the payment, when an IBAN, reference, address, currency or amount is not acceptable. The IBAN comes from the bill if it names one, else from the supplier or employee. A QR-IBAN needs a QR reference, `RF…` is sent as creditor reference, anything else as message. One payment group per currency (CHF, EUR); EUR to SEPA countries outside CH/LI carries service level SEPA; supplier payments ask for one booking per bill so each can be matched on the bank statement.
- **Exporting does not pay**: `expense_payment_exports` records each expense per file; the expense stays approved. Exporting it again needs an explicit confirmation, which the backend enforces too.
- **Schema**: `KONTO_PAIN001_XSD=<file> cargo test -p konto-core --test payments` validates the output with xmllint. The schema and the rules (Swiss Payment Standards 2026, customer credit transfer v2.3) come from [SIX](https://www.six-group.com/dam/download/banking-services/standardization/sps/ig-credit-transfer-xml-schema-sps-2026-en.zip).
- **Rationale**: The former payroll file was not valid: wrong namespace, identifications longer than 35 characters, clearing number before the BIC and both together, names and IBANs with characters that are not allowed.
- **Not covered yet**: a BIC for suppliers, other currencies, instant payments. EUR within Switzerland goes out as a domestic payment, which ends with euroSIC in November 2027.
- **Status**: Active

### TD-074: Password-Protected Backup File, Restored at Start
- **Decision**: New crate `konto-backup`. A `.kontobackup` file holds a database snapshot (`VACUUM INTO`, re-keyed to a random key) and all uploaded files, in a chunked AES-256-GCM stream. The random per-backup key is wrapped by the backup password with Argon2id and has nothing to do with the device key, which is never in the file. Uploads are decrypted one at a time in memory; nothing is written to disk in plaintext.
- **Restore**: The whole file is read, checked, re-keyed to this device and migrated in `restore-staging/`. Only then is a journal (`restore.json`) written, and the next start swaps the data by renames before anything is opened. An interrupted swap continues; if the restored data does not start, the former data comes back. Former data stays encrypted in `before-restore-<time>/` for 30 days, in case the wrong backup was chosen. Backups containing unknown migrations are refused.
- **Keys**: The current device key is kept. If it is unavailable (lost keychain entry, forgotten master password) a new one is stored and the app returns to keychain mode. An existing keychain key is never overwritten.
- **Rationale**: The device key lives only in the OS keychain, so a file copy of the data directory cannot be opened on another computer. Swapping at start avoids replacing a database that is in use.
- **Access**: The desktop commands need an access token of an active administrator, checked against the database. Restore needs none while the app is locked, failed to start or is not set up, since nobody can sign in then. File dialogs open in Rust; the webview never supplies a path.
- **Untrusted content**: A backup may come from someone else. Files for the public `/uploads` folder must be in a known place and of a type the upload handlers accept, and are never written through a symbolic link. `LocalStorage` and logo loading refuse keys that leave their folder, because those keys are read from the database.
- **Not covered**: The browser/server version has no backup function yet.
- **Status**: Active

### TD-075: Moving Books From bexio
- **Decision**: One bexio journal row becomes one posted entry, recognised by the row's Id (`journal_entries.bexio_id`, migration 000098). Amounts are booked in the ledger currency; the original currency and rate are kept. The VAT code goes on the net row only. Year-opening rows (9100) after the first year and the moves of the result (9200, 2979/2970) are not booked, because balances carry over from the bookings; skipped openings are compared with the ledger and differences reported. Every row is reported as imported, skipped with a reason, or an error.
- **Decision**: Starting on a cut-over date uses two imports. Opening balances are one posted entry on balance sheet accounts. Open items are documents without revenue, expense or VAT; the amounts are already in 1100 and 2000. Foreign customer items get an entry of 1100 against itself that only carries the exchange rate. They cannot be cancelled, only corrected in the journal.
- **Decision**: The balance sheet adds the result not yet carried forward to 2979: the total of all revenue, expense and 9xxx accounts. This holds for open, closed and imported years alike. Closing a fiscal year now posts its closing entry instead of leaving a draft.
- **Rationale**: The former import told rows apart by reference, so all but the first row of each invoice was dropped silently, and a second run doubled contacts, projects and time entries.
- **Not covered yet**: closing entries of earlier closed years remain drafts. Only the split between 2970 and 2979 differs until they are posted.
- **Status**: Active

### TD-076: Acquisition Tax and Foreign-Currency Expenses
- **Decision**: VAT category `acquisition` (codes BZ81, BZ26) marks services bought from abroad. The supplier is paid the bill amount; approval adds the tax as debit 1170 / credit 2200. With the net tax rate method the debit goes to the expense account instead, as no input tax can be deducted. The report and eCH-0217 list it separately (`acquisitionTax`, Ziffer 382/383). Expenses in another currency are converted at the exchange rate of the expense date. Payments are booked on the payment date and clear the payable at its booked amount; the rest is an exchange gain or loss.
- **Rationale**: A Swiss company registered for VAT owes this tax on foreign services even when the net effect is zero. Before, a bill of USD 100 was booked as CHF 100.
- **Not covered yet**: partial input tax deduction. Expenses approved earlier keep their old amounts.
- **Status**: Active

### TD-077: Amount Columns Are REAL
- **Decision**: Migration 000100 rebuilds `expenses.advances` and `total_reimbursement` as REAL. A test rejects `DECIMAL` columns in any table.
- **Rationale**: SQLite stores whole numbers in a `DECIMAL` column as INTEGER, which sqlx cannot read back as a decimal, so every new expense failed to load.
- **Status**: Active

### TD-078: The IBAN Paid Is the IBAN Approved
- **Decision**: Approval stores the IBAN that would be paid (`expenses.approved_iban`, migration 000101). If another one applies later, because the bill, the supplier or the employee record changed or because there was none at approval, the payment screen shows both and the export answers 409 until the request names the new IBAN for that expense (`confirmed_ibans`). This is separate from `repeat_confirmed`, covers only the IBAN the user saw, is asked at every export and is written to the audit log. Changes of expenses and contacts are logged with old and new values.
- **Older expenses**: whatever was approved before the migration, or taken over as an open item, counts as approved without an IBAN and is asked about at every export.
- **Receipts**: the same migration rebuilds `expense_line` and `expense_receipt`, whose foreign key named a table that does not exist. Rows without an expense stay in `<table>_old`.
- **Last administrator**: the server refuses to deactivate the last active admin or take the role away.
- **Rationale**: Changing the bank details of an approved bill is the usual way to divert a payment.
- **Status**: Active

### TD-079: Migrations Use One Connection, Deleting Asks in the App
- **Decision**: All migrations run on a separate pool with a single connection (`konto_db::connection::single_connection`). Tests that need the real pool open an encrypted file, not an in-memory database.
- **Rationale**: After one pooled connection changes a table, the others still hold the old columns. Migration 000100 failed at start for this reason, but only with the real pool.
- **Decision**: Questions before deleting use `confirmDelete` (`frontend/src/lib/confirm.ts`), never `window.confirm`, which answers "yes" silently in the packaged macOS app. Resetting the database and changing the master password need an administrator's token, checked in Rust; reset needs none while nobody can sign in.
- **Status**: Active

### TD-080: Amounts, Currency and Country on Sales Documents
- **Decision**: Net and VAT of every line are rounded to centimes when a document is saved. Invoices and credit notes print their own currency and each VAT rate with its base (`pdf_common.rs`). A credit note is converted at the rate of the invoice it corrects. The QR bill is only printed where the standard allows it: a CH/LI account, CHF or EUR, and an amount above zero.
- **Decision**: Countries are stored as ISO codes. Names such as "Schweiz" are converted when saved and when used (`country.rs`), because VAT rules, QR codes and payment files need the code.
- **Decision**: Text from users enters the PDF source as a string literal, never as markup.
- **Rationale**: Every document said CHF whatever its currency, line rates were computed against the whole invoice, and a customer in "Schweiz" was treated as an export.
- **Not covered yet**: quotes and other documents (`pdf_document.rs`) still have their own template. Drafts saved earlier are rounded when they are next saved.
- **Status**: Active

### TD-081: VAT Method Is Chosen, Never Assumed
- **Decision**: New books start with the effective method. The net tax rate method (Saldosteuersatz) is only accepted with a rate above 0 and up to 10 percent, in setup and settings. Existing books keep their setting.
- **Decision**: Approving an expense sends the IBAN the approver was shown; the server refuses (409) if another one applies by then. Completes TD-078.
- **Rationale**: The default was a guessed rate of 6.2 percent, and without a rate the report silently used the effective method.
- **Status**: Active

### TD-082: Receipts Are Kept in the Encrypted Storage
- **Decision**: The receipt of an expense goes through `StorageService`, like attachments, so it is encrypted wherever the storage is. Only PDF and image files are accepted. Receipts stored earlier under `uploads/receipts` stay readable.
- **Rationale**: They were written as plain files next to an encrypted database.
- **Status**: Active

### TD-083: Logo and Profile Pictures Are Encrypted
- **Decision**: They stay in `uploads` of the working directory, but `konto_core::services::public_files` encrypts them with the data key as soon as the program has one, including those already there. The server decrypts them when a page or PDF needs them. A server started without a key keeps them as plain files, like its database. The desktop app works in `files` of its data folder, because an app started from the macOS Finder starts in `/`.
- **Decision**: Logos accept the same image types as profile pictures, and only these are served.
- **Status**: Active

### TD-084: The Desktop App Can Show a Hosted Konto
- **Decision**: "Connect to Maravilla Cloud" opens the normal browser. The sign-in returns a one-time code through a `maravilla-konto:` link, usable only by the app that asked (PKCE). The app then passes the requests of its own screens to the hosted Konto (`src-tauri/src/relay.rs`), so there is one set of screens. The connection is stored encrypted with the data key.
- **Decision**: The app remembers every connected organisation, each with its own sign-in, and switches between them and the books on the computer. The switch is the company name next to the logo. On the web it lists the organisations as of the last sign-in, each with its own address.
- **Decision**: The books on the computer are never changed, uploaded or merged by connecting alone. People switch between the two. A link from a web page only ever leads to a question.
- **Decision**: Right after connecting, people with books on the computer choose: open the hosted ones, or copy theirs there. The copy is an ordinary backup under a one-time password that replaces the hosted books as a whole; replacing existing ones needs a second confirmation. From then on the hosted books are the ones that count: recurring invoices and reminders stop on the computer, so customers do not get them twice.
- **Not covered yet**: working offline with a hosted Konto. Books are never synchronized or merged in both directions.
- **Status**: Active

### TD-087: The App's Relay to a Hosted Konto Needs a Secret
- **Decision**: The address of the relay on this computer contains a secret made anew at every start. Requests are judged by the parsed target address, and a relay ends when people switch or disconnect.
- **Rationale**: The relay adds the sign-in to every request. Without the secret, any program or other user of the computer could use it while the app is open. The sign-in itself cannot be revoked one by one; it ends after 12 hours, and removing somebody's access works at once.
- **Status**: Active

### TD-085: The Desktop App Offers Updates
- **Decision**: The app looks for a new version at start and every six hours and asks before installing it. The notice is outside the unlock gate, so a version that fails to start can still be replaced.
- **Rationale**: The updater was configured, but nothing called it (`dialog` is an option of Tauri 1). Versions up to 0.1.0-beta.8 must be replaced by hand once.
- **Status**: Active

### TD-086: Access Is an Active User With an Email Address
- **Decision**: Inviting somebody means creating a user with an email address and a role; there is no separate invitation. In a hosted Konto people then sign in with the Maravilla account that has this confirmed address, so users there have no password, and `POST /users` accepts none. They need not belong to the organisation, which is how trustees see all their clients with one sign-in. Existing employees get a login with `POST /employees/{id}/access`; an active user with the same address is linked and keeps the role.
- **Rationale**: One list shows everybody with access, and removing access there works at once, in the browser and in the desktop app.
- **Status**: Active

### TD-088: A Host May Provide the Mail Server
- **Decision**: Whoever hosts Konto can provide a mail server with `provided_mail::provide`. It is used while no own mail server is active. The sender is the company's name with an addition of the host, answers go to the company. The password is kept outside the books and never shown; the daily count is kept where replacing the books does not reset it. Nobody provides one in the desktop app or a self-hosted Konto, where nothing changes.
- **Rationale**: Invoices can be sent at once. Everybody shares the reputation of the address, so nobody may pose as the host or send without limit.
- **Status**: Active

### TD-089: Automatic Reminders Need an Answer
- **Decision**: The setup asks whether Konto sends payment reminders by itself. Until an administrator has answered, it sends none and books no reminder fees. Books from before are asked once. If the address is missing too, all questions about the company are asked: that is the case for books created without the setup.
- **Rationale**: Reminders reach customers and cost them money. They ran without anybody having agreed.
- **Status**: Active

### TD-090: Screens of a Host Live Outside This Repository
- **Decision**: `frontend/src/host` is an empty slot. Whoever hosts Konto replaces the folder when building the web version and can add a banner, a menu for switching and texts, and say that people sign in with the host. This repository contains no server of a host and none of its web screens. The desktop app's connection to Maravilla Cloud stays here, because the app is built from here.
- **Rationale**: Open source and hosted code stay apart, and there is still only one Konto.
- **Status**: Active

### TD-091: Invitations Are Written by the Server
- **Decision**: A host can provide the text of invitations with `invitations::provide`. Konto emails it when an administrator adds a person, and shows it for passing on by hand. The request names only the person; the text cannot be changed.
- **Rationale**: Whoever could choose the text could send anything from the shared address.
- **Status**: Active

### TD-092: Assistants Work With the Books on Screen
- **Decision**: The desktop app is also an MCP server. An assistant starts the app's own program with `--mcp`; that process speaks the protocol, in its versions with and without a handshake, and passes each tool call to the running app over a socket or named pipe that only this computer account can open. There is no network port. Each assistant has its own secret in a file only the owner can read. The app keeps its hash with the user who connected it, sealed with the data key; disconnecting ends the access at once.
- **Tools**: They use the REST API as that user, so the role in the database decides every time. Drafting and committing are separate: issuing, emailing, posting and recording a payment name recipient or total, which must match the books, and are marked as destructive. Everything read from the books is labelled as data.
- **Books**: Always those open in the app, on this computer or hosted. The user allows an assistant for each set of books separately; for others every call is refused, and each answer names the company and the place. Books that were copied to the cloud and rest on this computer stay closed.
- **Hosted books**: Calls take the same way as the screens and use their sign-in, which the app holds in memory only. It ends when the user signs out or after the usual hours; an own, longer sign-in for assistants would have outlived somebody's removal from the organisation. Another person signed in at the same computer does not inherit the permission.
- **Screens**: After every call that may change something the app loads its open page again. A page with a form is left alone, so nothing typed is lost. Changes made elsewhere do not appear by themselves yet.
- **Files**: The assistant's process reads a file by its full path. Only documents are read, recognised by content, up to 10 MB, never from hidden, system or program folders, links resolved. Plain text and files elsewhere can only be chosen by the user in Konto. The roots of MCP clients are not used: the protocol deprecates them and does not treat them as access control. Files are returned as pictures and as a resource, so no unencrypted copy is left on the disk.
- **Assistants**: One table (`known.rs`) names the documented settings file of Claude Desktop, Claude Code, Codex with the ChatGPT desktop app (they share one), Gemini CLI, Antigravity, VS Code with Copilot, Cursor and Windsurf. For all others the user copies an entry. Tool schemas use only the plain part of JSON Schema that all of them accept.
- **Configuration**: Connecting shows the file and the command first, changes only the entry `konto`, keeps every other value, writes in one step, leaves a copy from before (`*.before-konto`), tries the connection and checks that the entry is still there. A file Konto cannot parse, or another server named `konto`, is left alone.
- **Not used**: Install links (Cursor, VS Code), `.mcpb` bundles (Claude Desktop) and the assistants' own command lines. After those Konto could not check, back up or undo the change in the same way everywhere. A plugin for ChatGPT is a possible later step; whether it works from a local marketplace is not verified.
- **Amounts and dates**: They are turned into plain values once, before any check, and only those are sent.
- **Rationale**: Remote-only assistants (ChatGPT in the browser) are not supported, because that would mean opening the books on this computer to the internet.
- **Status**: Active

### TD-093: The Desktop App Can Stay Without a Window
- **Decision**: Closing the window ends Konto as before, unless an assistant is connected or the user wants it to stay; then it hides and an icon in the menu bar or taskbar opens or quits it. The first time, a dialog says so and offers to quit. "Quit" always quits.
- **Rationale**: Assistants need the running app. Nobody should have a program running without knowing.
- **Status**: Active

### TD-094: Emails Go Out Through SMTP, Resend or Brevo
- **Decision**: An administrator chooses any mail server or their own account at Resend or Brevo. Those two need only an API key, sender address and name, and are used through their HTTP APIs, because a Brevo API key does not work for SMTP. Their addresses are fixed in the code, redirects are not followed. Settings from before are `smtp`. A mail server provided by a host (TD-088) stays the default until own settings are switched on.
- **Keys**: The key is stored like the SMTP password, in the encrypted database. It is never returned or logged, and neither is a provider's answer, which may repeat it. A stored key or password belongs to one provider and one server name; for another one, or for weaker encryption, it has to be entered again.
- **Not twice**: Konto does not repeat an email by itself unless the provider refused it for its speed. If a provider did not confirm one, the user is told that it may have been sent; sending the same one again within 30 minutes uses the same idempotency key. All others get a new key, so an invoice can be sent again on purpose.
- **Errors**: `AppError::Refused` carries a code, which the frontend translates (`mail.error_…`). Brevo accepts emails from unknown senders and drops them later, so the test email first asks Brevo whether the sender is known.
- **Limits**: 40 MB per email at Resend and 20 MB at Brevo, attachments in Base64 included. A file of 10 MB, the most Konto accepts, fits both.
- **Hosts**: `mail_host::only_public` allows only mail servers with public addresses and mail ports, and connects to the address that was checked. Whoever hosts Konto for others switches it on. It is off otherwise, because a mail server in the own network is normal there.
- **Encryption**: "None" used to demand STARTTLS and so never worked with servers without it. It now allows an unencrypted connection, but only without a user name and never where only public servers are allowed. A password always needs encryption, because somebody in between can hide that the server offers it.
- **Status**: Active

### TD-095: Personal API Keys
- **Decision**: Everybody can create API keys (`konto_` and 256 random bits, sent as bearer token) under Settings, API. Only the SHA-256 hash is stored; the key is shown once. A key is read-only unless full access is chosen, may have a last day, and shows the day of its last use. It acts as its owner: the role in the database decides on every request, and deactivating the owner stops it at once.
- **Limits**: `NOT_FOR_KEYS` in `key_access.rs` names the routes no key reaches, not even for reading: users, passwords, invitations, access for employees and the keys themselves. A key can also not create an employee together with a login, and gets no tokens. So a leaked key cannot make itself permanent.
- **Managing**: Owners see and revoke their own keys, administrators those of everybody, never the key itself. Revoking deletes the entry; the audit log keeps who created and revoked it.
- **Backups**: Restored books have no API keys. A revoked key would work again otherwise, and books from elsewhere would bring keys nobody knows about.
- **Hosts**: A host that checks sign-ins itself must decide how long the keys of somebody who lost access there may work; `ApiKeyService::is_key` and `hash` help to recognise them. Maravilla Cloud lets the keys of the organisation's own people rest 14 days after their last sign-in.
- **Desktop app**: The page is left out for the books on the computer, whose address changes at every start.
- **Reference**: Swagger UI at `/api-docs`, now with "Authorize".
- **Status**: Active

### TD-096: Assistants on the web reach a hosted Konto at `/mcp`
- **Decision:** Every Konto server answers assistants at `POST /api/v1/mcp` with the same tools as the desktop app (crate `konto-assistant`). Each tool calls the API as the person who allowed the assistant, so roles apply unchanged. Whoever hosts Konto can put a public address with a sign-in (OAuth) in front of it; Maravilla Cloud does so at `/mcp`.
- **Buttons:** Claude has a link that fills in name and address. ChatGPT has none for servers of one's own (checked December 2026), so its button copies the address, opens the plugins page and shows the steps. A true one-click button needs an entry in ChatGPT's directory.

### TD-097: Assistants can use everything Konto can do
- **Decision**: The common tasks are tools of their own. All other actions are in a catalogue: `find_actions` searches it and gives the exact arguments, and `read_action`, `add_action`, `change_action` and `final_action` run what it names. A list of two hundred tools would be too long for the assistants, and they would choose badly.
- **Honest marks**: Each action has a kind, and only the tool for that kind runs it, so what a tool says about itself is true for everything it runs. Actions that send emails or fetch something from elsewhere are always tools of their own.
- **Cannot drift apart**: `catalogue/schemas.json` is written from the API's own description. A test fails when the two differ (`UPDATE_ASSISTANT_SCHEMAS=1` writes it anew), when a route can neither be used by an assistant nor is listed with a reason in `catalogue/closed.json`, and when an action checks or takes over a field that its record does not have.
- **Final steps**: Issuing, approving, paying and deleting name the recipient, total or name, which must match the books, wherever a record has one. The tools tell the assistant to ask the user first.
- **Changes**: Many addresses of the API replace the whole record. For these the current record is read first and only the given fields change, so nothing is lost by not mentioning it.
- **Closed**: Users, passwords, invitations and API keys, the settings of the mail server, the first setup, and imports over existing books. The desktop app works with the user's own sign-in and not with a key, so the catalogue itself leaves these out. Roles and read-only keys are enforced by the API as before.
- **Bank lines**: The API books the full invoice when a bank line is matched. The tool therefore refuses when amount or currency differ.
- **Status**: Active

### TD-099: Accounts have a stored class, and bookings use account roles
- **Decision**: What an account is used for in reports is stored with it (`accounts.account_class`: cash, current asset, fixed asset, current liability, loan, equity, revenue, material, expense, system). Dashboards, cash flow and the VAT report no longer look at account numbers. Everything Konto books by itself goes to a role (`AccountRole`, stored in `default_accounts`) instead of a fixed number: receivables, payables, VAT, wages, annual result and so on.
- **Rationale**: The numbers were those of the Swiss chart. Other charts use the same numbers for other things.
- **Same figures as before**: The upgrade gives every account the class its number had. Roles that could be chosen in the settings but were ignored are set to the account that was really used. `tests/swiss_books` keeps a year of made-up books with its reports, and upgrades a database of the version before.
- **Kept on purpose**: 6999 (exchange gains) has the type revenue but counts among the expenses in dashboards, as it always did.
- **Changing a role**: Receivables and payables stay where they are while documents are unpaid, because payments clear the account a document was booked to. The type of the account must fit the role. An account with a role cannot be deleted.
- **Still Swiss by number**: The groups of the Swiss annual report and the import of a bexio journal, which exist only for the Swiss chart.
- **New accounts**: The type can be given. Without it, the number decides as before.
- **Status**: Active

### TD-100: The currency of the books is chosen at setup
- **Decision**: The ledger currency is the primary currency. The setup and the company settings choose it, and it is fixed once there is a journal entry, because amounts in the ledger are never converted afterwards.
- **One setting instead of two**: The default currency in the settings had no effect on bookings. The upgrade sets it to the currency the books are really kept in. Existing books stay in francs.
- **Screens**: Amounts of the ledger show its code instead of a fixed "CHF". Bank statement lines show the currency of their bank account.
- **Status**: Active

### TD-101: Own chart of accounts for German companies
- **Decision**: Konto ships its own selection of accounts with its own names, under the numbers in common use in Germany, in both usual orders (`de-04` as in the annual accounts, `de-03` by process). A company chooses at setup; the choice is fixed after the first entry or document. `company_settings.chart` holds it, and all existing books are `ch-kmu`.
- **Rationale**: Published charts may not be reprinted. A short list is also easier to use, and companies can add or import their own accounts.
- **Type and class**: Accounts that come without a type get one from their number, by the rules of the chosen chart. German accounts have no parents, as the numbers do not form a tree.
- **Leading zeros**: Numbers are stored as integers and shown with at least four digits in German books (0860).
- **Result of the year**: 9999 is Konto's own account for the closing entry; it has no counterpart in common use.
- **Hidden in German books**: Payroll, salary certificates, the Swiss annual report with shareholders, the Swiss VAT report, the net tax rate method, and the import of a bexio journal. Swiss VAT rates are switched off.
- **Scope**: GmbH and UG with VAT due when invoiced. The turnover of EUR 800,000 is only mentioned, never enforced.
- **Status**: Active

### TD-120: A VAT rate can name the accounts it books to
- **Decision**: `vat_rates` has an optional revenue, tax and input tax account. Without them a booking uses the accounts of the roles, as before, so Swiss books do not change.
- **German rates**: Installed with the German chart: 19 and 7 % on sales and purchases, the kinds of sales without VAT, purchases from the EU and services under § 13b UStG (§§ 1a, 4, 12, 13b and 19 UStG, gesetze-im-internet.de, read 30 December 2026). The Swiss rates are switched off.
- **Revenue account**: The account of the rate replaces the default revenue account and the accounts of other rates. An account chosen by hand stays.
- **Customers**: In German books a customer in Germany is charged 19 % by default, and so is an EU customer without a VAT ID. A small business (VAT exempt) gets the § 19 code and deducts no input tax. The rate of each line can be changed.
- **Not covered**: The figures for the VAT return, several rates on one expense, and VAT due when paid.
- **Status**: Active

### TD-121: SEPA QR code (GiroCode) on EUR invoices
- **Decision**: A EUR invoice carries the code of EPC069-12, version 002: UTF-8, error correction M, amount 0.01 to 999999999.99, beneficiary at most 70 characters and a structured ISO 11649 creditor reference, the same one the bank import matches.
- **When**: The account is in the SEPA area (the country list of EPC409-09). Outside the EEA, including Switzerland, the BIC is needed as well.
- **Swiss accounts**: Where the Swiss QR bill is possible too, `company_settings.eur_payment_code` decides. The default is the QR bill, so existing invoices look as before. EUR invoices to accounts in other SEPA countries now carry the code.
- **Source**: European Payments Council, EPC069-12 version 2.1 (read 30 December 2026 from a copy; the council's site does not allow automated downloads). Version 3.1 of 19 March 2024 was not read in full: search excerpts show the same error correction, size limit and BIC rule; its element lengths are not checked.
- **Status**: Active

### TD-122: German invoices are checked before they are issued
- **Decision**: In German books an invoice is issued only with the company's address, a tax number or VAT ID, the customer's address, a delivery date and a VAT rate on every line; cross-border cases need both VAT IDs, and a small business cannot charge VAT. The invoice prints the sentence that says why no VAT is charged. Swiss books are not checked.
- **Small amounts**: Up to EUR 250 the tax number, delivery date and customer address are not asked for, except where the customer owes the tax or goods go to another EU country (§ 33 UStDV).
- **Sources**: §§ 14 and 14a UStG, §§ 31, 33 and 34a UStDV, gesetze-im-internet.de, read 30 December 2026.
- **Recurring invoices**: The day an invoice is made is taken as its delivery date.
- **Wording**: German invoices say "USt." instead of "MWST", and a credit note is a "Rechnungskorrektur".
- **Not covered**: Company register details (§ 35a GmbHG), e-invoices, German number format on the PDF, and the same checks for credit notes.
- **Status**: Active

## TD-123: German numbers, wording and company statements

- Documents of a company with a German chart write 1.234,50; screens do the same
  (`Numbers`, `showAmount`). The Swiss QR bill keeps its own format.
- German screen texts are written the Swiss way. For a German company "ss" words
  become "ß" and "MWST" becomes "USt." when a text is looked up, so there is no
  second German catalog (`lib/german-wording.ts`).
- GmbH and UG: legal form, seat, register court and number, managing directors
  and a supervisory board chair are printed below invoices and credit notes and
  required before an invoice is issued (§ 35a (1) GmbHG, gesetze-im-internet.de,
  read 30 December 2026). The seat defaults to the city of the address. Not
  covered: statements about capital, companies in liquidation, and the text of
  e-mails.

## TD-124: Proper books for German companies (GoBD, 28.11.2019)

Rz. 58-59, 64, 85, 94 and 107-112, and § 146 (4) AO, read 30 December 2026.
Applies to companies with a German chart; Swiss books behave as before.

- Posting gives an entry a running number, a time and a person (also in Swiss
  books, as information only).
- Database triggers refuse to change or delete posted entries, their lines, the
  change log and kept documents.
- A reversal keeps both entries posted and linked (`reverses_id`).
- The books can be locked up to a day, and a lock is never taken back. Expenses
  arriving late and reversals of locked entries are booked on an open day; all
  other bookings in a locked period are refused. The year's closing entry is exempt.
- Receipts and attachments of booked documents are not deleted.
- Old and new values of company settings, contacts, accounts, VAT rates and bank
  accounts are written to the change log by triggers, set up again at each start.
- The PDF of an invoice or credit note is kept when issued (Swiss books too) and
  German books hand out that file.
- Not covered: data access export (Z3), process documentation, retention periods,
  and someone who can open the database file and drop the triggers.

## TD-125: German VAT return figures

- Field numbers from the form USt 1 A 2027 (BMF, 22 December 2026) and its
  instructions, read 30 December 2026; the letter says it differs from 2026 only
  editorially, so 2026 and 2027 are offered and later years refused.
- Bases are cut to whole euros. Tax for 81, 86, 89 and 93 is computed from the
  cut base, as the form does; tax of § 13b and other rates is entered with cents.
- Input tax is what was booked to the input tax accounts by entries with a
  purchase code. Revenue without a VAT code is listed, not guessed into a field.
- § 13b has two codes: a supplier from the EU (46/47) or other cases (84/85).
  0 % abroad has two: export (43) or service not taxable in Germany (45).
- VAT due when paid (§ 20 UStG, up to EUR 800,000, on permission) is a setting.
  Taxed sales count with each payment; exempt and 0 % sales stay on their
  invoice date; a credit note counts only if the invoice had been paid.
- Not covered: fields 37, 39, 50, 62-65, 69, 73/74, 76/77/80, advance payments
  received before the service, switching the method with open invoices, and
  imported open items under VAT due when paid.

## TD-126: Receiving e-invoices

- XRechnung in UBL or CII and ZUGFeRD/Factur-X (CII inside the PDF) are read
  with an own reader on quick-xml; lopdf takes the XML out of the PDF. Document
  types are refused, files are limited to 10 MB.
- The XML counts, not the picture. The file is kept as the expense's receipt.
- The expense is created pending; approval books it. Each entry of the VAT
  breakdown becomes a part (`expense_vat`) with its own code and stated tax.
- Tax that cannot be deducted (another rate, a Swiss company) is part of the
  cost. Credit notes are refused for now. The same number from the same supplier
  is entered once.
- Unknown suppliers become contacts. An IBAN that differs from the contact's is
  warned about; approval still confirms the IBAN.
- Not checked against the EN 16931 rules: a receiver has to book what arrived.

## TD-127: Issuing e-invoices

- One CII writer serves both forms. XRechnung 3.0 is offered as an XML download
  for issued invoices and credit notes; the invoice PDF of a German company is a
  ZUGFeRD / Factur-X PDF (profile EN 16931, PDF/A-3b). Where data for an
  e-invoice is missing, the PDF is made without it and the download says what is
  missing.
- Typst writes PDF/A-3 and the attachment; the Factur-X metadata is added with
  lopdf afterwards.
- The XRechnung is kept at issue like the PDF. The customer number, else the
  invoice number, is the buyer reference; a routing ID for public buyers has no
  field of its own yet.
- Services not taxable in Germany (category O) need an invoice of their own, as
  the standard does not allow mixing them.
- Checked with the KoSIT validator 1.6.3 and the XRechnung 3.0.2 configuration
  of 2026-08-31. PDF/A conformance of the finished file is not checked with a
  PDF/A validator.

## TD-128: One reversal per entry

- Checking, writing and posting a reversal happen in one transaction, and a
  unique index on `reverses_id` refuses a second one.
- Books that already hold two reversals of an entry get a trigger instead; both
  stay. The journal names such entries. Versions before `reverses_id` existed are
  judged by the reference and text of the reversals.

## TD-129: Files and suppliers from strangers

- An e-invoice is at most 10 MB, its XML 5 MB with 200,000 elements; document
  types are refused. A PDF may have 600 streams, those unpacked while loading
  1 MB each; amounts beyond a trillion are not read.
- A supplier is matched by VAT ID, else by name, never by name against another
  VAT ID.
- An IBAN that differs from the stored one, or that nothing known confirms, keeps
  the expense out of payment files and payment until a person confirms it on the
  expense. API keys, and with them assistants, cannot confirm. It is never
  written to the contact.

## TD-130: Which period a sale belongs to

- Sales of invoices count in the period of the service date (§ 13 (1) Nr. 1 a
  UStG); an invoice written earlier counts on its date, which is never late.
  Goods into the EU count with the invoice, at the latest the month after.
- Bookings without an invoice count by their date.
- The switch between VAT due when invoiced and when paid is refused while
  invoices are open.

## TD-131: A confirmed IBAN, and limits before parsing

- Money for a received e-invoice goes only to the IBAN stored as confirmed on
  that expense, by a person or by having stored it on the contact. Any other
  IBAN, however it got there, waits for a new confirmation.
- A received PDF is not parsed. Only its streams are looked at, plain or
  deflated, with bounds on their number, the bytes read and the bytes unpacked.
  A PDF library that builds what a file claims cannot be bounded from outside.
  An invoice packed any other way is refused and the XML file is asked for.
  XML has bounded attributes.
