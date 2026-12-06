import { useEffect, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Paper,
  SimpleGrid,
  Stack,
  Text,
  TextInput,
  Title,
} from '@mantine/core';
import {
  IconCheck,
  IconChess,
  IconChessKnight,
  IconUser,
} from '@tabler/icons-react';
import { api } from '../api';
import type { AccountCheckResult, Platform } from '../types';

interface WelcomePageProps {
  initialPlatform: Platform | null;
  initialUsername: string | null;
  onConfirm: (account: AccountCheckResult) => void;
}

export function WelcomePage({
  initialPlatform,
  initialUsername,
  onConfirm,
}: WelcomePageProps) {
  const [platform, setPlatform] = useState<Platform>(initialPlatform ?? 'lichess');
  const [username, setUsername] = useState<string>(initialUsername ?? '');
  const [checking, setChecking] = useState(false);
  const [checkResult, setCheckResult] = useState<AccountCheckResult | null>(null);
  const [checkError, setCheckError] = useState<string | null>(null);

  useEffect(() => {
    const trimmed = username.trim();
    if (!trimmed) {
      setCheckResult(null);
      setCheckError(null);
      setChecking(false);
      return;
    }

    const validFormat = /^[a-zA-Z0-9_-]{2,64}$/.test(trimmed);
    if (!validFormat) {
      setCheckResult(null);
      setCheckError('Use 2–64 letters, numbers, underscores, or hyphens.');
      setChecking(false);
      return;
    }

    setChecking(true);
    setCheckError(null);
    let cancelled = false;
    const timer = setTimeout(async () => {
      try {
        const res = await api.checkPlatformAccount(platform, trimmed);
        if (cancelled) return;
        setCheckResult(res);
        if (!res.exists) {
          setCheckError(res.message ?? 'No account found');
        }
      } catch (err) {
        if (cancelled) return;
        setCheckResult(null);
        setCheckError(String(err));
      } finally {
        if (!cancelled) setChecking(false);
      }
    }, 450);

    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [platform, username]);

  const isReady = Boolean(checkResult?.exists && !checking);

  return (
    <Box className="welcome-bg">
      <Paper
        radius="lg"
        p={36}
        style={{
          width: '100%',
          maxWidth: 540,
          backgroundColor: 'rgba(22, 27, 38, 0.92)',
          border: '1px solid #262f42',
          boxShadow: '0 24px 60px rgba(0, 0, 0, 0.45)',
        }}
      >
        <Stack gap="lg" align="center">
          <Stack gap={6} align="center">
            <Title order={1} ta="center" fz={30} fw={800} c="#f1f5f9">
              Welcome to Stockfish Learner!
            </Title>
            <Text size="md" c="dimmed" ta="center">
              Learn. Improve. Play like you.
            </Text>
          </Stack>

          <SimpleGrid cols={2} spacing="md" style={{ width: '100%' }}>
            <button
              type="button"
              className={`platform-card ${platform === 'lichess' ? 'selected' : ''}`}
              onClick={() => setPlatform('lichess')}
            >
              <IconChessKnight size={36} stroke={1.6} color="#e2e8f0" />
              <Text fw={600} size="sm" c="#f1f5f9">
                Lichess
              </Text>
            </button>

            <button
              type="button"
              className={`platform-card ${platform === 'chesscom' ? 'selected' : ''}`}
              onClick={() => setPlatform('chesscom')}
            >
              <IconChess size={36} stroke={1.6} color="#e2e8f0" />
              <Text fw={600} size="sm" c="#f1f5f9">
                Chess.com
              </Text>
            </button>
          </SimpleGrid>

          <Text size="xs" c="#8c96a8" ta="center">
            You can always change this later in Settings.
          </Text>

          <TextInput
            value={username}
            onChange={(e) => setUsername(e.currentTarget.value)}
            placeholder="YourUsername"
            leftSection={<IconUser size={17} color="#8c96a8" />}
            rightSection={
              isReady ? <IconCheck size={17} color="#4ade80" /> : undefined
            }
            size="md"
            radius="md"
            style={{ width: '100%' }}
            styles={{
              input: {
                backgroundColor: '#131822',
                borderColor: '#2d374c',
                color: '#f1f5f9',
              },
            }}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && isReady && checkResult) {
                onConfirm(checkResult);
              }
            }}
          />

          {checking && (
            <Text size="xs" c="dimmed">
              Checking {platform === 'lichess' ? 'Lichess' : 'Chess.com'} account...
            </Text>
          )}

          {!checking && checkError && (
            <Alert color="red" variant="light" style={{ width: '100%' }} py={8}>
              <Text size="xs">{checkError}</Text>
            </Alert>
          )}

          {!checking && checkResult?.exists && (
            <Text size="xs" c="#86efac" ta="center">
              Found <strong>{checkResult.username}</strong> —{' '}
              {checkResult.official_game_count.toLocaleString()} official human games
              {checkResult.computer_game_count > 0 || checkResult.imported_game_count > 0
                ? ` (${checkResult.computer_game_count} computer, ${checkResult.imported_game_count} imported excluded from tier)`
                : ''}
            </Text>
          )}

          <Button
            fullWidth
            size="md"
            radius="md"
            disabled={!isReady}
            className={isReady ? 'confirm-btn-ready' : 'confirm-btn-idle'}
            onClick={() => {
              if (isReady && checkResult) onConfirm(checkResult);
            }}
          >
            Confirm
          </Button>
        </Stack>
      </Paper>
    </Box>
  );
}
