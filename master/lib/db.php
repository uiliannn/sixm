<?php
/**
 * SixM Master Server - Conexao PDO MySQL + Auto-Migracao
 */
require_once __DIR__ . '/../config.php';

function sixmDb(): PDO
{
    static $pdo = null;
    if ($pdo !== null) return $pdo;

    $dsn = sprintf('mysql:host=%s;dbname=%s;charset=%s', SIXM_DB_HOST, SIXM_DB_NAME, SIXM_DB_CHARSET);
    $opts = [
        PDO::ATTR_ERRMODE            => PDO::ERRMODE_EXCEPTION,
        PDO::ATTR_DEFAULT_FETCH_MODE => PDO::FETCH_ASSOC,
        PDO::ATTR_EMULATE_PREPARES   => false,
        PDO::MYSQL_ATTR_INIT_COMMAND => 'SET NAMES utf8mb4 COLLATE utf8mb4_unicode_ci',
    ];

    try {
        $pdo = new PDO($dsn, SIXM_DB_USER, SIXM_DB_PASS, $opts);
    } catch (PDOException $e) {
        error_log('[SixM] DB connection failed: ' . $e->getMessage());
        http_response_code(503);
        header('Content-Type: application/json; charset=utf-8');
        echo json_encode(['error' => 'Servico temporariamente indisponivel.']);
        exit;
    }

    sixmMigrate($pdo);
    return $pdo;
}

function sixmMigrate(PDO $pdo): void
{
    $file = __DIR__ . '/../schema.sql';
    if (!file_exists($file)) return;
    $sql = file_get_contents($file);
    if ($sql === false) return;

    $clean = preg_replace('/^\s*--.*$/m', '', $sql);
    $stmts = array_filter(array_map('trim', explode(';', $clean)), fn($s) => $s !== '');
    foreach ($stmts as $st) {
        try { $pdo->exec($st); } catch (PDOException $e) { error_log('[SixM] Migrate: ' . $e->getMessage()); }
    }
}
