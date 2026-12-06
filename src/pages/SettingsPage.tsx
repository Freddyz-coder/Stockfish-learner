import { useState } from 'react';
import {
  Alert,
  Badge,
  Button,
  Group,
  NumberInput,
  Paper,
  ScrollArea,
  SegmentedControl,
  Select,
  Slider,
  Stack,
  Switch,
  Tabs,
  Text,
  TextInput,
  Title,
} from '@mantine/core';
import {
  IconAlertTriangle,
  IconBan,
  IconCheck,
  IconFolder,
  IconInfoCircle,
  IconRefresh,
} from '@tabler/icons-react';
import { open } from '@tauri-apps/plugin-dialog';
import type {
  AppSettings,
  EngineStatus,
  Platform,
  ProfileRecord,
  StoragePaths,
} from '../types';

interface SettingsPageProps {
  settings: AppSettings;
  paths: StoragePaths;
  engineStatus: EngineStatus | null;
  activeProfile: ProfileRecord | null;
  ecoEntriesCount: number;
  noticeText: string;
  onUpdateSettings: (next: AppSettings) => Promise<void>;
  onRefreshEngine: () => Promise<void>;
  onRestartEngine: () => Promise<void>;
  onSwitchAccount: (platform: Platform, username: string) => Promise<void>;
  onRetrainActive: () => Promise<void>;
}

export function SettingsPage({
  settings,
  paths,
  engineStatus,
  activeProfile,
  ecoEntriesCount,
  noticeText,
  onUpdateSettings,
  onRefreshEngine,
  onRestartEngine,
  onSwitchAccount,
  onRetrainActive,
}: SettingsPageProps) {
  const [newPlatform, setNewPlatform] = useState<Platform>(
    settings.active_platform ?? 'lichess'
  );
  const [newUsername, setNewUsername] = useState(settings.active_username ?? '');
  const [retraining, setRetraining] = useState(false);
  const [switchingAccount, setSwitchingAccount] = useState(false);
  const [switchError, setSwitchError] = useState<string | null>(null);

  const patch = (partial: Partial<AppSettings>) => {
    void onUpdateSettings({ ...settings, ...partial });
  };

  const handleBrowseStockfish = async () => {
    const selected = await open({
      multiple: false,
      directory: false,
      title: 'Select Stockfish 19 Binary',
    });
    if (typeof selected === 'string') {
      await onUpdateSettings({ ...settings, custom_stockfish_path: selected });
      await onRestartEngine();
    }
  };

  const eloMin = engineStatus?.uci_elo_min ?? 1320;
  const eloMax = engineStatus?.uci_elo_max ?? 3190;

  return (
    <Stack gap="lg" style={{ maxWidth: 860 }}>
      <div>
        <Title order={2} fw={800}>
          Settings
        </Title>
        <Text size="sm" c="dimmed">
          Customize your experience
        </Text>
      </div>

      <Tabs defaultValue="engine" keepMounted={false}>
        <Tabs.List mb="lg">
          <Tabs.Tab value="engine">Engine</Tabs.Tab>
          <Tabs.Tab value="learning">Learning</Tabs.Tab>
          <Tabs.Tab value="appearance">Appearance</Tabs.Tab>
          <Tabs.Tab value="about">About</Tabs.Tab>
        </Tabs.List>

        <Tabs.Panel value="engine">
          <Stack gap="lg">
            {/* Engine Strength & Depth matching ExpectedOutputMockUp.png */}
            <Paper p="lg" radius="md" bg="#181d28" style={{ border: '1px solid #262f42' }}>
              <Stack gap="md">
                <Group justify="space-between" align="center">
                  <div>
                    <Text fw={700} size="sm">
                      Engine Strength
                    </Text>
                    <Text size="xs" c="dimmed">
                      Control Stockfish 19 playing strength (used in Stockfish 19 mode via UCI_LimitStrength).
                    </Text>
                  </div>
                  <Select
                    w={190}
                    size="sm"
                    value={settings.limit_strength ? 'limit' : 'full'}
                    onChange={(v) => patch({ limit_strength: v === 'limit' })}
                    data={[
                      { value: 'full', label: 'Full Strength' },
                      { value: 'limit', label: 'Limit Strength (Elo)' },
                    ]}
                  />
                </Group>

                {settings.limit_strength && (
                  <Group justify="space-between" align="center">
                    <Text size="xs" c="dimmed">
                      UCI_Elo ({eloMin} – {eloMax}, read from engine)
                    </Text>
                    <NumberInput
                      w={140}
                      size="xs"
                      min={eloMin}
                      max={eloMax}
                      value={settings.uci_elo}
                      onChange={(val) =>
                        typeof val === 'number' && patch({ uci_elo: val })
                      }
                    />
                  </Group>
                )}

                <Group justify="space-between" align="center">
                  <div>
                    <Text fw={700} size="sm">
                      Search Depth (plies)
                    </Text>
                    <Text size="xs" c="dimmed">
                      Half-moves passed directly to Stockfish as <code>go depth N</code> (1..N).
                    </Text>
                  </div>
                  <NumberInput
                    w={120}
                    size="sm"
                    min={1}
                    max={99}
                    value={settings.engine_depth}
                    onChange={(val) =>
                      typeof val === 'number' && patch({ engine_depth: val })
                    }
                  />
                </Group>

                {settings.engine_depth > 40 && (
                  <Alert color="yellow" variant="light" py={6}>
                    <Text size="xs">
                      Depths above 40 plies can take a very long time. Use the Stop button on the board screen if needed.
                    </Text>
                  </Alert>
                )}

                <div>
                  <Group justify="space-between" mb={6}>
                    <div>
                      <Text fw={700} size="sm">
                        Style Imitation
                      </Text>
                      <Text size="xs" c="dimmed">
                        How much your learned behavioral model influences moves in Custom Stockfish mode.
                      </Text>
                    </div>
                    <Badge size="lg" variant="default">
                      {Math.round(settings.style_influence * 100)}%
                    </Badge>
                  </Group>
                  <Slider
                    min={0}
                    max={100}
                    value={Math.round(settings.style_influence * 100)}
                    onChange={(pct) => patch({ style_influence: pct / 100 })}
                    color="blue"
                  />
                </div>

                <Group justify="space-between" align="center">
                  <div>
                    <Text fw={700} size="sm">
                      Max Allowable Centipawn Loss
                    </Text>
                    <Text size="xs" c="dimmed">
                      Guards Custom Stockfish against severe mistakes while still permitting personal style.
                    </Text>
                  </div>
                  <NumberInput
                    w={120}
                    size="sm"
                    min={0}
                    max={1500}
                    step={10}
                    suffix=" cp"
                    value={settings.max_centipawn_loss}
                    onChange={(val) =>
                      typeof val === 'number' && patch({ max_centipawn_loss: val })
                    }
                  />
                </Group>

                <Alert color="blue" variant="light" icon={<IconInfoCircle size={16} />} py={6}>
                  <Text size="xs">
                    Choosing a stylistically preferred move over Stockfish&apos;s top engine move can sacrifice up to Max Allowable Centipawn Loss in playing strength. Custom Stockfish keeps objective evaluation enabled rather than weakening search via UCI_LimitStrength.
                  </Text>
                </Alert>
              </Stack>
            </Paper>

            {/* Stockfish Binary Discovery & Status */}
            <Paper p="lg" radius="md" bg="#181d28" style={{ border: '1px solid #262f42' }}>
              <Stack gap="sm">
                <Group justify="space-between">
                  <Text fw={700} size="sm">
                    Stockfish 19 Binary Discovery
                  </Text>
                  <Badge color={engineStatus?.found ? 'green' : 'red'} variant="light">
                    {engineStatus?.found ? 'Found' : 'Not Found'}
                  </Badge>
                </Group>

                {engineStatus?.engine_name && (
                  <Text size="xs" c="#cbd5e1">
                    Reported Engine: <strong>{engineStatus.engine_name}</strong> (
                    <code>{engineStatus.binary_path}</code>)
                  </Text>
                )}

                {engineStatus?.version_warning && (
                  <Alert color="yellow" variant="light" py={6}>
                    <Text size="xs">{engineStatus.version_warning}</Text>
                  </Alert>
                )}

                {engineStatus?.last_error && (
                  <Alert color="red" variant="light" py={6}>
                    <Text size="xs">{engineStatus.last_error}</Text>
                  </Alert>
                )}

                <Group gap="xs">
                  <Button
                    size="xs"
                    variant="light"
                    leftSection={<IconFolder size={14} />}
                    onClick={handleBrowseStockfish}
                  >
                    Select Binary
                  </Button>
                  {settings.custom_stockfish_path && (
                    <Button
                      size="xs"
                      variant="subtle"
                      color="gray"
                      onClick={async () => {
                        await onUpdateSettings({ ...settings, custom_stockfish_path: null });
                        await onRestartEngine();
                      }}
                    >
                      Clear Custom Path
                    </Button>
                  )}
                  <Button
                    size="xs"
                    variant="default"
                    leftSection={<IconRefresh size={14} />}
                    onClick={onRefreshEngine}
                  >
                    Re-scan
                  </Button>
                  <Button size="xs" variant="default" onClick={onRestartEngine}>
                    Restart Engine
                  </Button>
                </Group>

                <Switch
                  label="Fallback to system Stockfish (/usr/bin/stockfish) if stockfish/ folder is empty"
                  size="xs"
                  checked={settings.allow_system_stockfish}
                  onChange={async (e) => {
                    await onUpdateSettings({
                      ...settings,
                      allow_system_stockfish: e.currentTarget.checked,
                    });
                    await onRestartEngine();
                  }}
                />
              </Stack>
            </Paper>

            {/* Danger Zone Visual Mockup matching ExpectedOutputMockUp.png */}
            <div className="danger-zone-card">
              <Stack gap="md">
                <Group gap="sm" align="center">
                  <IconAlertTriangle size={24} color="#ef4444" />
                  <div>
                    <Text fw={800} c="#f87171" size="md">
                      Danger Zone
                    </Text>
                    <Text size="xs" c="#fca5a5">
                      Proceed with caution. These actions are irreversible.
                    </Text>
                  </div>
                </Group>

                <Group justify="space-between" align="center">
                  <div>
                    <Text fw={700} size="sm" c="#f1f5f9">
                      Reset Application Data
                    </Text>
                    <Text size="xs" c="dimmed">
                      Removes your profile, games and settings.
                    </Text>
                  </div>
                  <Button
                    disabled
                    variant="default"
                    leftSection={<IconBan size={15} />}
                    style={{ opacity: 0.7 }}
                  >
                    Not implemented yet
                  </Button>
                </Group>

                <Group justify="space-between" align="center">
                  <div>
                    <Text fw={700} size="sm" c="#f1f5f9">
                      Uninstall Application
                    </Text>
                    <Text size="xs" c="dimmed">
                      Removes the application from your computer.
                    </Text>
                  </div>
                  <Button
                    disabled
                    variant="default"
                    leftSection={<IconBan size={15} />}
                    style={{ opacity: 0.7 }}
                  >
                    Not implemented yet
                  </Button>
                </Group>
              </Stack>
            </div>

            <Group gap="xs">
              <IconInfoCircle size={16} color="#60a5fa" />
              <Text size="xs" c="dimmed">
                These features will be available in a later update.
              </Text>
            </Group>
          </Stack>
        </Tabs.Panel>

        <Tabs.Panel value="learning">
          <Stack gap="lg">
            <Paper p="lg" radius="md" bg="#181d28" style={{ border: '1px solid #262f42' }}>
              <Stack gap="md">
                <Text fw={700} size="sm">
                  Active Player Account
                </Text>
                {activeProfile && (
                  <Text size="xs" c="#86efac">
                    Currently active: <strong>{activeProfile.username}</strong> (
                    {activeProfile.platform}) · Tier{' '}
                    <strong>{activeProfile.tier.toUpperCase()}</strong>
                  </Text>
                )}

                <SegmentedControl
                  value={newPlatform}
                  onChange={(v) => setNewPlatform(v as Platform)}
                  data={[
                    { label: 'Lichess', value: 'lichess' },
                    { label: 'Chess.com', value: 'chesscom' },
                  ]}
                />

                <Group align="flex-end">
                  <TextInput
                    label="Username"
                    placeholder="YourUsername"
                    style={{ flex: 1 }}
                    value={newUsername}
                    onChange={(e) => setNewUsername(e.currentTarget.value)}
                  />
                  <Button
                    color="green"
                    leftSection={<IconCheck size={15} />}
                    loading={switchingAccount}
                    disabled={!newUsername.trim()}
                    onClick={async () => {
                      setSwitchingAccount(true);
                      setSwitchError(null);
                      try {
                        await onSwitchAccount(newPlatform, newUsername.trim());
                      } catch (err) {
                        setSwitchError(String(err));
                      } finally {
                        setSwitchingAccount(false);
                      }
                    }}
                  >
                    Sync & Re-learn Account
                  </Button>
                </Group>

                {switchError && (
                  <Alert color="red" variant="light" py={6}>
                    <Text size="xs">{switchError}</Text>
                  </Alert>
                )}
              </Stack>
            </Paper>

            <Paper p="lg" radius="md" bg="#181d28" style={{ border: '1px solid #262f42' }}>
              <Stack gap="md">
                <Text fw={700} size="sm">
                  Dataset & Training Options
                </Text>

                <Group justify="space-between">
                  <div>
                    <Text size="sm" fw={600}>
                      Newest Games Cap
                    </Text>
                    <Text size="xs" c="dimmed">
                      Maximum recent games downloaded per sync (official tier still uses true platform total).
                    </Text>
                  </div>
                  <NumberInput
                    w={130}
                    size="xs"
                    min={20}
                    max={10000}
                    step={100}
                    value={settings.max_games_to_download}
                    onChange={(val) =>
                      typeof val === 'number' && patch({ max_games_to_download: val })
                    }
                  />
                </Group>

                <Switch
                  label="Include games against computer/AI in behavioral model training (excluded from official tier)"
                  checked={settings.include_computer_games_in_training}
                  onChange={(e) =>
                    patch({ include_computer_games_in_training: e.currentTarget.checked })
                  }
                />

                <Switch
                  label="Include imported PGN games in behavioral model training (excluded from official tier)"
                  checked={settings.include_imported_games_in_training}
                  onChange={(e) =>
                    patch({ include_imported_games_in_training: e.currentTarget.checked })
                  }
                />

                <Switch
                  label="Deterministic Custom Stockfish move choice (always pick highest blended utility)"
                  checked={settings.deterministic_custom_play}
                  onChange={(e) =>
                    patch({ deterministic_custom_play: e.currentTarget.checked })
                  }
                />

                <Group>
                  <Button
                    size="sm"
                    variant="light"
                    loading={retraining}
                    disabled={!activeProfile}
                    onClick={async () => {
                      setRetraining(true);
                      try {
                        await onRetrainActive();
                      } finally {
                        setRetraining(false);
                      }
                    }}
                  >
                    Retrain Model With Current Inclusion Rules
                  </Button>
                </Group>
              </Stack>
            </Paper>
          </Stack>
        </Tabs.Panel>

        <Tabs.Panel value="appearance">
          <Paper p="lg" radius="md" bg="#181d28" style={{ border: '1px solid #262f42' }}>
            <Stack gap="md">
              <Group justify="space-between">
                <Text size="sm" fw={600}>
                  Board Theme
                </Text>
                <Select
                  w={180}
                  value={settings.board_theme}
                  onChange={(v) => v && patch({ board_theme: v })}
                  data={[
                    { value: 'brown', label: 'Classic Brown' },
                    { value: 'blue', label: 'Slate Blue' },
                    { value: 'green', label: 'Tournament Green' },
                  ]}
                />
              </Group>

              <Switch
                label="Show algebraic board coordinates (a–h, 1–8)"
                checked={settings.show_coordinates}
                onChange={(e) => patch({ show_coordinates: e.currentTarget.checked })}
              />
            </Stack>
          </Paper>
        </Tabs.Panel>

        <Tabs.Panel value="about">
          <Stack gap="lg">
            <Paper p="lg" radius="md" bg="#181d28" style={{ border: '1px solid #262f42' }}>
              <Stack gap="xs">
                <Title order={4}>Resolved Persistent Storage Paths (Linux XDG / Tauri v2)</Title>
                <Text size="xs" c="dimmed">
                  Application data (SQLite DB, PGNs, profiles, trained models) and configuration are stored cleanly in standard Linux directories:
                </Text>
                <Text size="xs">
                  <strong>App Config Dir:</strong> <code>{paths.app_config_dir}</code>
                </Text>
                <Text size="xs">
                  <strong>Settings File:</strong> <code>{paths.settings_path}</code>
                </Text>
                <Text size="xs">
                  <strong>App Data Dir:</strong> <code>{paths.app_data_dir}</code>
                </Text>
                <Text size="xs">
                  <strong>SQLite Database:</strong> <code>{paths.db_path}</code>
                </Text>
                <Text size="xs">
                  <strong>Models Directory:</strong> <code>{paths.models_dir}</code>
                </Text>
                <Text size="xs">
                  <strong>PGNs Directory:</strong> <code>{paths.pgns_dir}</code>
                </Text>
                <Text size="xs">
                  <strong>Writable Stockfish Data Dir:</strong>{' '}
                  <code>{paths.data_stockfish_dir}</code>
                </Text>
                <Text size="xs">
                  <strong>PuzzleDatabase Watch Dir:</strong>{' '}
                  <code>{paths.workspace_puzzle_dir}</code> (Data dir: <code>{paths.data_puzzle_dir}</code>)
                </Text>
                <Text size="xs">
                  <strong>Unpacked Puzzles Cache:</strong>{' '}
                  <code>{paths.puzzles_unpacked_dir}</code>
                </Text>
                <Text size="xs">
                  <strong>Bundled ECO Openings Dir:</strong>{' '}
                  <code>{paths.resource_eco_dir}</code> ({ecoEntriesCount.toLocaleString()} entries loaded)
                </Text>
                {engineStatus && (
                  <Text size="xs" c="dimmed" mt={4}>
                    <strong>Stockfish discovery search order:</strong>{' '}
                    {engineStatus.searched_paths.join(' -> ')}
                  </Text>
                )}
              </Stack>
            </Paper>

            <Paper p="lg" radius="md" bg="#181d28" style={{ border: '1px solid #262f42' }}>
              <Title order={4} mb="xs">
                Licenses & Opening Database Attribution
              </Title>
              <ScrollArea h={180}>
                <Text size="xs" style={{ whiteSpace: 'pre-wrap' }} c="dimmed">
                  {noticeText ||
                    'JeffML/eco.json (MIT License) + GPL-3.0-or-later chess dependencies.'}
                </Text>
              </ScrollArea>
            </Paper>
          </Stack>
        </Tabs.Panel>
      </Tabs>
    </Stack>
  );
}
