CREATE TABLE IF NOT EXISTS users (
    user_id INTEGER PRIMARY KEY,
    quality TEXT NOT NULL DEFAULT 'best',
    format TEXT NOT NULL DEFAULT 'auto',
    notifications INTEGER NOT NULL DEFAULT 1,
    autoplay INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS library (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('track', 'album', 'artist')),
    source TEXT NOT NULL,
    source_id TEXT NOT NULL,
    title TEXT NOT NULL,
    subtitle TEXT,
    cover_url TEXT,
    added_at TEXT NOT NULL,
    -- Fiche complète d'un titre (JSON) : la bibliothèque se relit sans
    -- redemander chaque titre au catalogue.
    data TEXT,
    UNIQUE (user_id, kind, source, source_id)
);
CREATE INDEX IF NOT EXISTS idx_library_lookup ON library (user_id, kind, added_at DESC);

CREATE TABLE IF NOT EXISTS history (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL,
    source TEXT NOT NULL,
    source_id TEXT NOT NULL,
    title TEXT NOT NULL,
    subtitle TEXT,
    cover_url TEXT,
    viewed_at TEXT NOT NULL,
    UNIQUE (user_id, source, source_id)
);
CREATE INDEX IF NOT EXISTS idx_history_lookup ON history (user_id, viewed_at DESC);

CREATE TABLE IF NOT EXISTS audio_cache (
    source TEXT NOT NULL,
    source_id TEXT NOT NULL,
    format TEXT NOT NULL,
    quality TEXT NOT NULL,
    telegram_file_id TEXT NOT NULL,
    telegram_file_unique_id TEXT,
    created_at TEXT NOT NULL,
    PRIMARY KEY (source, source_id, format, quality)
);

-- Fichiers audio conservés sur disque pour l'API (app iOS) : contrairement au
-- cache Telegram (audio_cache), qui ne garde qu'un file_id distant, ici c'est
-- le fichier lui-même qui doit rester disponible pour être re-streamé.
CREATE TABLE IF NOT EXISTS stream_cache (
    source TEXT NOT NULL,
    source_id TEXT NOT NULL,
    format TEXT NOT NULL,
    quality TEXT NOT NULL,
    file_path TEXT NOT NULL,
    content_type TEXT NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY (source, source_id, format, quality)
);

-- Coffre audio Drivecord : copie des morceaux préparés, en morceaux dans un salon
-- Discord (services/audio_vault.py). `chunks` : liste JSON des morceaux.
CREATE TABLE IF NOT EXISTS audio_vault (
    source TEXT NOT NULL,
    source_id TEXT NOT NULL,
    format TEXT NOT NULL,
    quality TEXT NOT NULL,
    filename TEXT NOT NULL,
    size INTEGER NOT NULL,
    chunks TEXT NOT NULL,
    content_type TEXT NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY (source, source_id, format, quality)
);

CREATE TABLE IF NOT EXISTS allowed_users (
    user_id INTEGER PRIMARY KEY,
    display_name TEXT,
    is_admin INTEGER NOT NULL DEFAULT 0,
    added_by INTEGER,
    added_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS invites (
    token TEXT PRIMARY KEY,
    created_by INTEGER NOT NULL,
    created_at TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    used_by INTEGER,
    used_at TEXT,
    max_uses INTEGER NOT NULL DEFAULT 1,
    uses INTEGER NOT NULL DEFAULT 0,
    revoked INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS access_requests (
    user_id INTEGER PRIMARY KEY,
    display_name TEXT,
    username TEXT,
    requested_at TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending',
    resolved_by INTEGER,
    resolved_at TEXT
);
CREATE INDEX IF NOT EXISTS idx_access_requests_status ON access_requests (status, requested_at DESC);

-- Écoutes réelles (« scrobbles ») : une ligne par morceau écouté assez
-- longtemps dans l'app (moitié du titre ou 4 min, la règle de Last.fm), ou
-- importé depuis l'historique Last.fm (origin = 'lastfm'). Base des stats
-- d'écoute de l'app — à ne pas confondre avec `history` (fiches consultées).
CREATE TABLE IF NOT EXISTS plays (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL,
    played_at TEXT NOT NULL,
    title TEXT NOT NULL,
    artist TEXT NOT NULL,
    album TEXT,
    source TEXT,
    source_id TEXT,
    artist_source_id TEXT,
    album_source_id TEXT,
    cover_url TEXT,
    duration_seconds INTEGER,
    listened_seconds INTEGER,
    origin TEXT NOT NULL DEFAULT 'sona',
    UNIQUE (user_id, played_at, title, artist)
);
CREATE INDEX IF NOT EXISTS idx_plays_user_time ON plays (user_id, played_at);

-- Comptes de l'app iOS, connectés avec Last.fm. Un compte n'accède à l'app
-- qu'une fois accepté par un admin (status = 'approved'). `user_id` est
-- l'espace de données du compte (bibliothèque, historique, réglages,
-- écoutes) : le premier admin reprend celui de l'ancien jeton unique
-- (API_USER_ID) pour garder ses données.
CREATE TABLE IF NOT EXISTS app_accounts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    lastfm_username TEXT NOT NULL UNIQUE COLLATE NOCASE,
    display_name TEXT,
    avatar_url TEXT,
    status TEXT NOT NULL DEFAULT 'pending',
    is_admin INTEGER NOT NULL DEFAULT 0,
    user_id INTEGER NOT NULL UNIQUE,
    lastfm_session_key TEXT,
    scrobble_to_lastfm INTEGER NOT NULL DEFAULT 1,
    share_listening INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL,
    decided_at TEXT,
    decided_by INTEGER
);

-- Comptes Supabase (service sona-accounts) rattachés à un compte de l'app : l'UUID est l'identité, `account_id` l'espace de données.
CREATE TABLE IF NOT EXISTS supabase_links (
    uid TEXT PRIMARY KEY,
    account_id INTEGER NOT NULL UNIQUE,
    created_at TEXT NOT NULL
);

-- Sessions de l'app : seule l'empreinte SHA-256 du jeton est stockée.
CREATE TABLE IF NOT EXISTS app_sessions (
    token_hash TEXT PRIMARY KEY,
    account_id INTEGER NOT NULL,
    created_at TEXT NOT NULL,
    last_used_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_app_sessions_account ON app_sessions (account_id);

-- Playlists de l'app : créées à la main ou importées (Deezer, Spotify,
-- Apple Music). Pendant un import, `import_status` vaut 'importing' et
-- `import_done` / `import_total` donnent l'avancement à l'app.
CREATE TABLE IF NOT EXISTS playlists (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL,
    name TEXT NOT NULL,
    description TEXT,
    cover_url TEXT,
    origin TEXT,
    origin_url TEXT,
    import_status TEXT NOT NULL DEFAULT 'done',
    import_total INTEGER,
    import_done INTEGER NOT NULL DEFAULT 0,
    import_missing INTEGER NOT NULL DEFAULT 0,
    import_error TEXT,
    visibility TEXT NOT NULL DEFAULT 'private',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    -- Rapport d'import : titres retenus mais à vérifier, et titres ajoutés
    -- par la dernière resynchronisation ; date de celle-ci.
    import_uncertain INTEGER NOT NULL DEFAULT 0,
    import_added INTEGER NOT NULL DEFAULT 0,
    synced_at TEXT,
    custom_cover TEXT
);
CREATE INDEX IF NOT EXISTS idx_playlists_user ON playlists (user_id, updated_at DESC);

-- Rapport d'import d'une playlist, titre par titre (services/playlist_import.py) :
-- le titre lu à la source, ce qui a été retenu, et pourquoi. `origin_key`
-- reconnaît un titre déjà importé à la resynchronisation ; `fixed` : corrigé
-- à la main, plus jamais remis en cause.
CREATE TABLE IF NOT EXISTS playlist_import_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    playlist_id INTEGER NOT NULL REFERENCES playlists (id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    origin_key TEXT NOT NULL,
    original TEXT NOT NULL,
    status TEXT NOT NULL,
    reason TEXT,
    matched TEXT,
    entry_id INTEGER,
    fixed INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_import_items ON playlist_import_items (playlist_id, position);

-- Morceaux d'une playlist, recopiés tels quels (pas de nouvelle requête au
-- catalogue pour l'afficher). Un même titre peut y figurer deux fois : une
-- entrée s'identifie par son `id`, pas par le morceau.
CREATE TABLE IF NOT EXISTS playlist_tracks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    playlist_id INTEGER NOT NULL REFERENCES playlists (id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    source TEXT NOT NULL,
    source_id TEXT NOT NULL,
    title TEXT NOT NULL,
    artist TEXT NOT NULL,
    album TEXT,
    year TEXT,
    duration_seconds INTEGER,
    cover_url TEXT,
    artist_source_id TEXT,
    album_source_id TEXT,
    added_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_playlist_tracks_order ON playlist_tracks (playlist_id, position);

-- Source audio (vidéo YouTube, piste SoundCloud) servie pour chaque morceau
-- — celle du fichier en cache, ou du flux direct —, et celles signalées
-- comme « mauvaise version » depuis l'app (clip, live...), jamais reprises.
CREATE TABLE IF NOT EXISTS stream_sources (
    source TEXT NOT NULL,
    source_id TEXT NOT NULL,
    video_id TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (source, source_id)
);

CREATE TABLE IF NOT EXISTS rejected_sources (
    source TEXT NOT NULL,
    source_id TEXT NOT NULL,
    video_id TEXT NOT NULL,
    rejected_at TEXT NOT NULL,
    PRIMARY KEY (source, source_id, video_id)
);

-- Clips vidéo (services/clips.py) : le clip retenu pour chaque morceau, puis les
-- clips signalés comme mauvais depuis l'app, jamais reproposés. (Une première
-- version calait le clip sur le morceau : ses colonnes `sync_state`,
-- `offset_seconds` et `sync_error` peuvent exister dans une base déjà créée ;
-- elles ne servent plus.)
CREATE TABLE IF NOT EXISTS clip_sources (
    source TEXT NOT NULL,
    source_id TEXT NOT NULL,
    video_id TEXT NOT NULL,
    title TEXT NOT NULL,
    channel TEXT NOT NULL DEFAULT '',
    kind TEXT NOT NULL DEFAULT 'clip',
    duration_seconds INTEGER,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (source, source_id)
);

CREATE TABLE IF NOT EXISTS rejected_clips (
    source TEXT NOT NULL,
    source_id TEXT NOT NULL,
    video_id TEXT NOT NULL,
    rejected_at TEXT NOT NULL,
    PRIMARY KEY (source, source_id, video_id)
);

-- Moments : réaction (emoji, petit mot) à un instant précis d'un titre,
-- visible des amis quand ils l'écoutent (voir routers/extras.py).
CREATE TABLE IF NOT EXISTS track_moments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL,
    source TEXT NOT NULL,
    source_id TEXT NOT NULL,
    position REAL NOT NULL,
    emoji TEXT NOT NULL,
    text TEXT,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_moments_track ON track_moments (source, source_id);

-- Écrans associés pour « Écouter sur la TV / PS5 » (appli YouTube pilotée
-- à distance, voir services/tv_cast.py).
CREATE TABLE IF NOT EXISTS tv_screens (
    user_id INTEGER NOT NULL,
    screen_id TEXT NOT NULL,
    name TEXT NOT NULL,
    lounge_token TEXT NOT NULL,
    linked_at TEXT NOT NULL,
    PRIMARY KEY (user_id, screen_id)
);

-- Page publique « J'écoute » : un lien secret par compte, qui montre en
-- direct le titre en cours (voir routers/public.py).
CREATE TABLE IF NOT EXISTS public_links (
    user_id INTEGER PRIMARY KEY,
    token TEXT NOT NULL UNIQUE,
    created_at TEXT NOT NULL
);

-- Sona Connect : appareils enregistrés (PC…), gardés dans « Appareils »
-- même quand ils sont éteints ; un appui les pilote (voir services/connect.py).
CREATE TABLE IF NOT EXISTS connect_saved (
    user_id INTEGER NOT NULL,
    device_id TEXT NOT NULL,
    name TEXT NOT NULL,
    kind TEXT NOT NULL,
    saved_at TEXT NOT NULL,
    -- Nom choisi par l'utilisateur (sinon celui que donne l'appareil).
    label TEXT,
    -- Oublié : plus listé, et un PC ne s'y réinscrit plus tout seul.
    hidden INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (user_id, device_id)
);


-- Analyse audio d'un titre en cache (AutoMix) : sonie intégrée (LUFS),
-- début réel, moment de l'outro, fin réelle — en secondes.
CREATE TABLE IF NOT EXISTS track_analysis (
    source TEXT NOT NULL,
    source_id TEXT NOT NULL,
    loudness REAL NOT NULL,
    start REAL NOT NULL,
    mix_out REAL NOT NULL,
    end_time REAL NOT NULL,
    duration REAL NOT NULL,
    analyzed_at TEXT NOT NULL,
    PRIMARY KEY (source, source_id)
);
-- (tempo, grille de temps et tonalité : colonnes ajoutées par les migrations)

-- Liens de partage d'un titre, d'un album ou d'une playlist Sona
-- (routers/share.py) : une page publique en lecture seule — pochette, titres,
-- extraits de 30 s —, jamais l'audio complet. Jeton aléatoire de 128 bits,
-- révocable, expiration facultative. Titre, sous-titre et pochette sont
-- recopiés à la création : la page s'affiche sans rien redemander.
-- Fichiers audio envoyés par une personne (réécrits au propre, voir services/uploads.py).
CREATE TABLE IF NOT EXISTS uploads (
    id TEXT PRIMARY KEY,
    user_id INTEGER NOT NULL,
    title TEXT NOT NULL,
    artist TEXT NOT NULL,
    album TEXT,
    duration_seconds INTEGER NOT NULL,
    mime TEXT NOT NULL,
    size INTEGER NOT NULL,
    path TEXT NOT NULL,
    chunks TEXT,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_uploads_user ON uploads (user_id);

CREATE TABLE IF NOT EXISTS share_links (
    token TEXT PRIMARY KEY,
    user_id INTEGER NOT NULL,
    kind TEXT NOT NULL,
    source TEXT NOT NULL,
    ref TEXT NOT NULL,
    title TEXT NOT NULL,
    subtitle TEXT,
    cover_url TEXT,
    created_at TEXT NOT NULL,
    expires_at TEXT,
    revoked INTEGER NOT NULL DEFAULT 0,
    views INTEGER NOT NULL DEFAULT 0,
    last_viewed_at TEXT
);
CREATE INDEX IF NOT EXISTS idx_share_links_user ON share_links (user_id, created_at DESC);

-- Paroles en cache (services/lyrics.py), absences comprises (`payload`
-- NULL) : passé `expires_at`, le titre est recherché de nouveau.
CREATE TABLE IF NOT EXISTS lyrics_cache (
    cache_key TEXT PRIMARY KEY,
    payload TEXT,
    source TEXT,
    language TEXT,
    fetched_at TEXT NOT NULL,
    expires_at TEXT NOT NULL
);

-- Musique locale (services/local_library.py) : fichiers du dossier
-- LOCAL_MUSIC_DIR lus par mutagen. `id` = empreinte du chemin relatif ;
-- `norm` = « artiste titre » normalisé, pour retrouver la version lossless
-- d'un titre demandé depuis une autre source.
CREATE TABLE IF NOT EXISTS local_tracks (
    id TEXT PRIMARY KEY,
    path TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL,
    artist TEXT NOT NULL,
    album TEXT,
    year TEXT,
    duration_seconds INTEGER,
    track_number INTEGER,
    disc_number INTEGER,
    codec TEXT NOT NULL,
    lossless INTEGER NOT NULL DEFAULT 0,
    bitrate INTEGER,
    sample_rate INTEGER,
    bit_depth INTEGER,
    size INTEGER NOT NULL,
    mtime REAL NOT NULL,
    norm TEXT NOT NULL,
    isrc TEXT
);
CREATE INDEX IF NOT EXISTS idx_local_tracks_norm ON local_tracks (norm);
CREATE INDEX IF NOT EXISTS idx_local_tracks_album ON local_tracks (artist, album);

-- Exclus : titres inédits / exclusivités ajoutés à la main par l'admin
-- (services/exclusives.py). Le fichier audio vit sur Discord (webhook,
-- services/discord_storage.py) : `chunks` = JSON des morceaux de ~9,5 Mio.
-- L'artiste est rattaché à sa fiche (artist_source + artist_source_id) pour
-- que le titre apparaisse sur sa page ; `kind` = 'exclu', 'inedit' ou
-- 'titre' (titre normal d'un album de plateforme, absent des listes d'exclus).
CREATE TABLE IF NOT EXISTS exclusives (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    artist TEXT NOT NULL,
    artist_source TEXT,
    artist_source_id TEXT,
    year TEXT,
    kind TEXT NOT NULL DEFAULT 'exclu',
    duration_seconds INTEGER,
    mime TEXT NOT NULL,
    filename TEXT NOT NULL,
    size INTEGER NOT NULL,
    chunks TEXT NOT NULL,
    codec TEXT,
    lossless INTEGER NOT NULL DEFAULT 0,
    bitrate INTEGER,
    sample_rate INTEGER,
    bit_depth INTEGER,
    cover_chunks TEXT,
    cover_mime TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX IF NOT EXISTS idx_exclusives_artist ON exclusives (artist_source, artist_source_id);

-- Artistes privés : leurs exclus ne se voient et ne s'écoutent que par le propriétaire et les comptes de
-- `artist_access` (UUID Supabase). Voir app/api/privacy.py et rust/src/privacy.rs. `rev` change à chaque réglage :
-- les adresses de pochettes déjà données ne marchent plus.
CREATE TABLE IF NOT EXISTS artist_privacy (
    source TEXT NOT NULL,
    source_id TEXT NOT NULL,
    private INTEGER NOT NULL DEFAULT 1,
    rev INTEGER NOT NULL DEFAULT 1,
    PRIMARY KEY (source, source_id)
);
CREATE TABLE IF NOT EXISTS artist_access (
    source TEXT NOT NULL,
    source_id TEXT NOT NULL,
    uid TEXT NOT NULL,
    name TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (source, source_id, uid)
);
-- Zecki est privé dès la mise en ligne. OR IGNORE : le choix fait ensuite par le propriétaire est gardé.
INSERT OR IGNORE INTO artist_privacy (source, source_id, private) VALUES ('exclusive', 'zecki', 1);

-- Identités d'un artiste dont la page se choisit (ex. FEMTOGO / baby hayabusa / reggie petrucci) :
-- la page de cet artiste devient une discographie construite sur ses exclus, par identité et par album.
CREATE TABLE IF NOT EXISTS artist_personas (
    source TEXT NOT NULL,
    source_id TEXT NOT NULL,
    name TEXT NOT NULL,
    position INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (source, source_id, name)
);

-- Versions supplémentaires d'un exclu (ex. FLAC en plus du MP3) : même
-- stockage Discord, qualité propre. Le fichier d'origine reste dans `exclusives`.
CREATE TABLE IF NOT EXISTS exclusive_versions (
    id TEXT PRIMARY KEY,
    exclusive_id TEXT NOT NULL,
    codec TEXT,
    lossless INTEGER NOT NULL DEFAULT 0,
    bitrate INTEGER,
    sample_rate INTEGER,
    bit_depth INTEGER,
    mime TEXT NOT NULL,
    filename TEXT NOT NULL,
    size INTEGER NOT NULL,
    chunks TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX IF NOT EXISTS idx_exclusive_versions ON exclusive_versions (exclusive_id);

-- Sosie musical : résultat calculé en tâche de fond (services/sosie.py). `match_user_id` NULL : personne
-- d'assez proche. `plays` : nombre d'écoutes au moment du calcul, pour savoir quand recommencer.
CREATE TABLE IF NOT EXISTS sosie_matches (
    user_id INTEGER PRIMARY KEY,
    match_user_id INTEGER,
    score REAL NOT NULL DEFAULT 0,
    plays INTEGER NOT NULL DEFAULT 0,
    computed_at TEXT NOT NULL
);

-- Annonces affichées à l'ouverture de l'app. AUTOINCREMENT : un numéro retiré ne resert jamais, les appareils
-- retiennent le dernier qu'ils ont montré.
-- Sessions et stations publiques en cours (écrites par le serveur Rust), reprises après un redémarrage.
CREATE TABLE IF NOT EXISTS live_state (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS announcements (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    title TEXT NOT NULL,
    body TEXT NOT NULL DEFAULT '',
    style TEXT NOT NULL DEFAULT 'simple',
    link TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);

-- Préférences du compte, partagées entre ses appareils (épinglés…) : une valeur JSON par clé, la dernière écriture gagne.
-- `updated_at` : millisecondes, donné par le serveur.
CREATE TABLE IF NOT EXISTS account_prefs (
    user_id INTEGER NOT NULL,
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (user_id, key)
);
