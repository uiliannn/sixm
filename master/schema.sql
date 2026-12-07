-- SixM Master Server - Schema MySQL (UTF8MB4, InnoDB)

CREATE TABLE IF NOT EXISTS sixm_users (
    id INT UNSIGNED AUTO_INCREMENT PRIMARY KEY,
    username VARCHAR(64) NOT NULL UNIQUE,
    email VARCHAR(160) DEFAULT '',
    password_hash VARCHAR(255) NOT NULL,
    is_active TINYINT(1) NOT NULL DEFAULT 1,
    created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    INDEX idx_active (is_active)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS sixm_tokens (
    id INT UNSIGNED AUTO_INCREMENT PRIMARY KEY,
    user_id INT UNSIGNED NOT NULL,
    token_hash CHAR(64) NOT NULL UNIQUE,
    expires_at DATETIME NOT NULL,
    created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    INDEX idx_user (user_id),
    INDEX idx_expires (expires_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS sixm_servers (
    id INT UNSIGNED AUTO_INCREMENT PRIMARY KEY,
    owner_user_id INT UNSIGNED NOT NULL,
    server_key_hash CHAR(64) NOT NULL UNIQUE,
    name VARCHAR(128) NOT NULL,
    description VARCHAR(512) DEFAULT '',
    region VARCHAR(16) NOT NULL DEFAULT 'BR',
    tags VARCHAR(255) DEFAULT '',
    udp_endpoint VARCHAR(160) NOT NULL DEFAULT '',
    manifest_url VARCHAR(512) NOT NULL DEFAULT '',
    players_online INT UNSIGNED NOT NULL DEFAULT 0,
    max_players INT UNSIGNED NOT NULL DEFAULT 32,
    game_build VARCHAR(64) DEFAULT '',
    protocol_version INT UNSIGNED NOT NULL DEFAULT 1,
    is_listed TINYINT(1) NOT NULL DEFAULT 1,
    last_heartbeat DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
    INDEX idx_listed_hb (is_listed, last_heartbeat),
    INDEX idx_region (region),
    INDEX idx_owner (owner_user_id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
