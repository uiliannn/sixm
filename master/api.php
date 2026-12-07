<?php
/**
 * SixM Master Server — API JSON Publica e de Servidores
 *
 * GET:
 *   ?action=servers            — lista servidores (filtros: q, region, tag, online_only=1)
 *   ?action=server&id=<id>     — detalhes de um servidor
 *   ?action=me                 — valida sessao Bearer/X-SixM-Token
 *
 * POST:
 *   ?action=register           — cria conta SixM
 *   ?action=login              — autentica e retorna Bearer token (30 dias)
 *   ?action=logout             — revoga token atual
 *   ?action=register_server    — (auth) registra servidor e retorna server_key
 *   ?action=heartbeat          — (server_key) atualiza status online e players
 *   ?action=delete_server      — (auth dono) remove servidor
 */
require_once __DIR__ . '/lib/db.php';

header('Content-Type: application/json; charset=utf-8');
header('Access-Control-Allow-Origin: *');
header('Access-Control-Allow-Methods: GET, POST, OPTIONS');
header('Access-Control-Allow-Headers: Content-Type, Authorization, X-SixM-Token');

if ($_SERVER['REQUEST_METHOD'] === 'OPTIONS') {
    http_response_code(204);
    exit;
}

function sixmJson(mixed $data, int $code = 200): never
{
    http_response_code($code);
    echo json_encode($data, JSON_UNESCAPED_UNICODE | JSON_PRETTY_PRINT);
    exit;
}

function sixmError(string $msg, int $code = 400): never
{
    sixmJson(['ok' => false, 'error' => $msg], $code);
}

function readBody(): array
{
    $ct = $_SERVER['CONTENT_TYPE'] ?? '';
    if (stripos($ct, 'application/json') !== false) {
        $raw = file_get_contents('php://input');
        $d = json_decode($raw ?: '{}', true);
        return is_array($d) ? $d : [];
    }
    return $_POST;
}

function getToken(): string
{
    $hdr = $_SERVER['HTTP_AUTHORIZATION'] ?? $_SERVER['REDIRECT_HTTP_AUTHORIZATION'] ?? '';
    if (preg_match('/Bearer\s+([a-f0-9]{32,128})/i', $hdr, $m)) return $m[1];
    $alt = trim((string)($_SERVER['HTTP_X_SIXM_TOKEN'] ?? ''));
    if (preg_match('/^[a-f0-9]{32,128}$/i', $alt)) return $alt;
    return '';
}

function getAuthUser(PDO $pdo): ?array
{
    $tok = getToken();
    if ($tok === '') return null;
    $stmt = $pdo->prepare(
        'SELECT u.id, u.username, u.email
         FROM sixm_tokens t
         JOIN sixm_users u ON u.id = t.user_id
         WHERE t.token_hash = :th AND t.expires_at > NOW() AND u.is_active = 1
         LIMIT 1'
    );
    $stmt->execute([':th' => hash('sha256', $tok)]);
    $u = $stmt->fetch();
    return $u ?: null;
}

function requireAuthUser(PDO $pdo): array
{
    $u = getAuthUser($pdo);
    if (!$u) sixmError('Autenticacao necessaria. Faca login no SixM.', 401);
    return $u;
}

function issueUserToken(PDO $pdo, int $uid): string
{
    $tok = bin2hex(random_bytes(32));
    $exp = date('Y-m-d H:i:s', time() + 30 * 86400);
    $pdo->prepare('DELETE FROM sixm_tokens WHERE expires_at < NOW()')->execute();
    $pdo->prepare('INSERT INTO sixm_tokens (user_id, token_hash, expires_at) VALUES (:u, :h, :e)')
        ->execute([':u' => $uid, ':h' => hash('sha256', $tok), ':e' => $exp]);
    return $tok;
}

$action = $_GET['action'] ?? '';
$pdo = sixmDb();

switch ($action) {
    case 'servers':
        $q          = trim((string)($_GET['q'] ?? ''));
        $region     = trim((string)($_GET['region'] ?? ''));
        $tag        = trim((string)($_GET['tag'] ?? ''));
        $onlineOnly = !empty($_GET['online_only']);

        $sql = 'SELECT s.id, s.name, s.description, s.region, s.tags, s.udp_endpoint, s.manifest_url,
                       s.players_online, s.max_players, s.game_build, s.protocol_version, s.last_heartbeat,
                       u.username AS owner_username,
                       (TIMESTAMPDIFF(SECOND, s.last_heartbeat, NOW()) <= :ttl) AS is_online
                FROM sixm_servers s
                JOIN sixm_users u ON u.id = s.owner_user_id
                WHERE s.is_listed = 1';
        $params = [':ttl' => SIXM_HEARTBEAT_TTL_SEC];

        if ($onlineOnly) {
            $sql .= ' AND TIMESTAMPDIFF(SECOND, s.last_heartbeat, NOW()) <= :ttl2';
            $params[':ttl2'] = SIXM_HEARTBEAT_TTL_SEC;
        }
        if ($q !== '') {
            $sql .= ' AND (s.name LIKE :q1 OR s.description LIKE :q2 OR s.tags LIKE :q3)';
            $like = '%' . $q . '%';
            $params[':q1'] = $like;
            $params[':q2'] = $like;
            $params[':q3'] = $like;
        }
        if ($region !== '' && strtoupper($region) !== 'ALL') {
            $sql .= ' AND s.region = :reg';
            $params[':reg'] = strtoupper($region);
        }
        if ($tag !== '') {
            $sql .= ' AND s.tags LIKE :tag';
            $params[':tag'] = '%' . $tag . '%';
        }

        $sql .= ' ORDER BY is_online DESC, s.players_online DESC, s.last_heartbeat DESC LIMIT 200';
        $stmt = $pdo->prepare($sql);
        $stmt->execute($params);
        $rows = $stmt->fetchAll();

        foreach ($rows as &$r) {
            $r['id'] = (int)$r['id'];
            $r['players_online'] = (int)$r['players_online'];
            $r['max_players'] = (int)$r['max_players'];
            $r['protocol_version'] = (int)$r['protocol_version'];
            $r['is_online'] = (bool)$r['is_online'];
        }
        unset($r);

        sixmJson([
            'ok'           => true,
            'count'        => count($rows),
            'servers'      => $rows,
            'generated_at' => date('c'),
        ]);
        break;

    case 'server':
        $id = filter_input(INPUT_GET, 'id', FILTER_VALIDATE_INT);
        if (!$id) sixmError('ID invalido.', 400);
        $stmt = $pdo->prepare(
            'SELECT s.id, s.name, s.description, s.region, s.tags, s.udp_endpoint, s.manifest_url,
                    s.players_online, s.max_players, s.game_build, s.protocol_version, s.last_heartbeat,
                    u.username AS owner_username,
                    (TIMESTAMPDIFF(SECOND, s.last_heartbeat, NOW()) <= :ttl) AS is_online
             FROM sixm_servers s
             JOIN sixm_users u ON u.id = s.owner_user_id
             WHERE s.id = :id AND s.is_listed = 1 LIMIT 1'
        );
        $stmt->execute([':ttl' => SIXM_HEARTBEAT_TTL_SEC, ':id' => $id]);
        $row = $stmt->fetch();
        if (!$row) sixmError('Servidor nao encontrado.', 404);
        $row['is_online'] = (bool)$row['is_online'];
        sixmJson(['ok' => true, 'server' => $row]);
        break;

    case 'register':
        if ($_SERVER['REQUEST_METHOD'] !== 'POST') sixmError('Use POST.', 405);
        $in = readBody();
        $user = trim((string)($in['username'] ?? ''));
        $pass = (string)($in['password'] ?? '');
        $email = trim((string)($in['email'] ?? ''));

        if (!preg_match('/^[a-zA-Z0-9_.-]{3,32}$/', $user)) {
            sixmError('Usuario deve ter 3-32 caracteres (letras, numeros, _, ., -).', 400);
        }
        if (strlen($pass) < 6) {
            sixmError('Senha deve ter pelo menos 6 caracteres.', 400);
        }

        $chk = $pdo->prepare('SELECT id FROM sixm_users WHERE username = :u LIMIT 1');
        $chk->execute([':u' => $user]);
        if ($chk->fetch()) sixmError('Usuario ja existe.', 409);

        $hash = password_hash($pass, PASSWORD_BCRYPT, ['cost' => 11]);
        $pdo->prepare('INSERT INTO sixm_users (username, email, password_hash, is_active) VALUES (:u, :e, :h, 1)')
            ->execute([':u' => $user, ':e' => mb_substr($email, 0, 160), ':h' => $hash]);
        $uid = (int)$pdo->lastInsertId();
        $tok = issueUserToken($pdo, $uid);

        sixmJson(['ok' => true, 'token' => $tok, 'user' => ['id' => $uid, 'username' => $user]], 201);
        break;

    case 'login':
        if ($_SERVER['REQUEST_METHOD'] !== 'POST') sixmError('Use POST.', 405);
        $in = readBody();
        $user = trim((string)($in['username'] ?? ''));
        $pass = (string)($in['password'] ?? '');

        $stmt = $pdo->prepare('SELECT id, username, password_hash, is_active FROM sixm_users WHERE username = :u LIMIT 1');
        $stmt->execute([':u' => $user]);
        $row = $stmt->fetch();
        if (!$row || !(int)$row['is_active'] || !password_verify($pass, $row['password_hash'])) {
            sixmError('Usuario ou senha invalidos.', 401);
        }
        $tok = issueUserToken($pdo, (int)$row['id']);
        sixmJson(['ok' => true, 'token' => $tok, 'user' => ['id' => (int)$row['id'], 'username' => $row['username']]]);
        break;

    case 'me':
        $u = requireAuthUser($pdo);
        sixmJson(['ok' => true, 'user' => $u]);
        break;

    case 'logout':
        $tok = getToken();
        if ($tok !== '') {
            $pdo->prepare('DELETE FROM sixm_tokens WHERE token_hash = :h')->execute([':h' => hash('sha256', $tok)]);
        }
        sixmJson(['ok' => true]);
        break;

    case 'register_server':
        if ($_SERVER['REQUEST_METHOD'] !== 'POST') sixmError('Use POST.', 405);
        $u = requireAuthUser($pdo);
        $in = readBody();

        $name        = trim((string)($in['name'] ?? ''));
        $description = trim((string)($in['description'] ?? ''));
        $region      = strtoupper(trim((string)($in['region'] ?? 'BR')));
        $tags        = trim((string)($in['tags'] ?? ''));
        $udp         = trim((string)($in['udp_endpoint'] ?? ''));
        $manifestUrl = trim((string)($in['manifest_url'] ?? ''));
        $maxPlayers  = max(2, min(512, (int)($in['max_players'] ?? 32)));
        $gameBuild   = trim((string)($in['game_build'] ?? ''));

        if ($name === '' || mb_strlen($name) > 128) sixmError('Nome do servidor invalido (1-128 chars).', 400);
        if ($manifestUrl !== '' && !preg_match('#^https?://#i', $manifestUrl)) {
            sixmError('manifest_url deve comecar com https:// ou http://.', 400);
        }

        $serverKey = 'sxm_' . bin2hex(random_bytes(24));
        $keyHash   = hash('sha256', $serverKey);

        $stmt = $pdo->prepare(
            'INSERT INTO sixm_servers (owner_user_id, server_key_hash, name, description, region, tags, udp_endpoint, manifest_url, max_players, game_build, protocol_version, is_listed, last_heartbeat)
             VALUES (:uid, :kh, :n, :d, :r, :t, :udp, :man, :mp, :gb, 1, 1, NOW())'
        );
        $stmt->execute([
            ':uid' => (int)$u['id'],
            ':kh'  => $keyHash,
            ':n'   => $name,
            ':d'   => mb_substr($description, 0, 512),
            ':r'   => mb_substr($region ?: 'BR', 0, 16),
            ':t'   => mb_substr($tags, 0, 255),
            ':udp' => mb_substr($udp, 0, 160),
            ':man' => mb_substr($manifestUrl, 0, 512),
            ':mp'  => $maxPlayers,
            ':gb'  => mb_substr($gameBuild, 0, 64),
        ]);

        sixmJson([
            'ok'         => true,
            'server_id'  => (int)$pdo->lastInsertId(),
            'server_key' => $serverKey,
            'message'    => 'Servidor registrado! Guarde sua server_key para enviar heartbeats.',
        ], 201);
        break;

    case 'heartbeat':
        if ($_SERVER['REQUEST_METHOD'] !== 'POST') sixmError('Use POST.', 405);
        $in = readBody();
        $serverKey = trim((string)($in['server_key'] ?? ''));
        if ($serverKey === '') sixmError('server_key obrigatoria.', 401);

        $keyHash = hash('sha256', $serverKey);
        $stmt = $pdo->prepare('SELECT id FROM sixm_servers WHERE server_key_hash = :kh LIMIT 1');
        $stmt->execute([':kh' => $keyHash]);
        $srv = $stmt->fetch();
        if (!$srv) sixmError('server_key invalida.', 401);

        $players = max(0, min(512, (int)($in['players_online'] ?? 0)));
        $maxP    = isset($in['max_players']) ? max(2, min(512, (int)$in['max_players'])) : null;
        $udp     = isset($in['udp_endpoint']) ? trim((string)$in['udp_endpoint']) : null;
        $man     = isset($in['manifest_url']) ? trim((string)$in['manifest_url']) : null;

        $sql = 'UPDATE sixm_servers SET players_online = :p, last_heartbeat = NOW()';
        $params = [':p' => $players, ':id' => (int)$srv['id']];
        if ($maxP !== null) { $sql .= ', max_players = :mp'; $params[':mp'] = $maxP; }
        if ($udp !== null)  { $sql .= ', udp_endpoint = :udp'; $params[':udp'] = mb_substr($udp, 0, 160); }
        if ($man !== null)  { $sql .= ', manifest_url = :man'; $params[':man'] = mb_substr($man, 0, 512); }
        $sql .= ' WHERE id = :id';

        $pdo->prepare($sql)->execute($params);
        sixmJson(['ok' => true, 'server_id' => (int)$srv['id'], 'ttl_sec' => SIXM_HEARTBEAT_TTL_SEC]);
        break;

    case 'delete_server':
        if ($_SERVER['REQUEST_METHOD'] !== 'POST') sixmError('Use POST.', 405);
        $u = requireAuthUser($pdo);
        $in = readBody();
        $id = (int)($in['server_id'] ?? 0);
        if ($id <= 0) sixmError('server_id invalido.', 400);
        $stmt = $pdo->prepare('DELETE FROM sixm_servers WHERE id = :id AND owner_user_id = :uid');
        $stmt->execute([':id' => $id, ':uid' => (int)$u['id']]);
        if ($stmt->rowCount() === 0) sixmError('Servidor nao encontrado ou sem permissao.', 404);
        sixmJson(['ok' => true, 'message' => 'Servidor removido.']);
        break;

    case 'client_manifest':
        $dlDir = __DIR__ . '/downloads';
        $latestVer = '0.0.0';
        $latestFile = null;
        if (is_dir($dlDir)) {
            foreach (glob($dlDir . '/SixM-Client-v*.zip') ?: [] as $fp) {
                $bn = basename($fp);
                if (preg_match('/^SixM-Client-v(\d+\.\d+\.\d+)\.zip$/', $bn, $m)) {
                    if (version_compare($m[1], $latestVer, '>')) {
                        $latestVer = $m[1];
                        $latestFile = $fp;
                    }
                }
            }
        }
        if ($latestFile === null) {
            sixmError('Nenhum pacote SixM Client publicado ainda.', 404);
        }
        $bn = basename($latestFile);
        sixmJson([
            'ok' => true,
            'version' => $latestVer,
            'filename' => $bn,
            'url' => 'https://sixm.uilian.cloud/downloads/' . $bn,
            'size' => filesize($latestFile),
            'sha256' => hash_file('sha256', $latestFile),
        ]);
        break;

    default:
        sixmError('Acao invalida. Use: servers, server, client_manifest, register, login, me, logout, register_server, heartbeat, delete_server', 400);
}
