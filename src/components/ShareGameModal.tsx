import { useEffect, useState } from 'react';
import {
  Alert,
  Button,
  CopyButton,
  Group,
  Modal,
  Stack,
  Tabs,
  Text,
  TextInput,
  Textarea,
} from '@mantine/core';
import {
  IconCheck,
  IconCopy,
  IconDownload,
  IconFileText,
  IconTarget,
} from '@tabler/icons-react';
import { save } from '@tauri-apps/plugin-dialog';
import { api } from '../api';

interface ShareGameModalProps {
  opened: boolean;
  onClose: () => void;
  pgn: string;
  fen: string;
}

const MONO_STYLE = {
  fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
  fontSize: 12,
  userSelect: 'text' as const,
};

export function ShareGameModal({ opened, onClose, pgn, fen }: ShareGameModalProps) {
  const [fileName, setFileName] = useState(
    () => `stockfish-learner-${new Date().toISOString().slice(0, 10)}`
  );
  const [saving, setSaving] = useState(false);
  const [savedPath, setSavedPath] = useState<string | null>(null);
  const [saveError, setSaveError] = useState<string | null>(null);

  useEffect(() => {
    if (!opened) return;
    setSavedPath(null);
    setSaveError(null);
  }, [opened]);

  const handleDownload = async () => {
    setSaving(true);
    setSavedPath(null);
    setSaveError(null);
    try {
      const baseName = fileName.trim() || 'stockfish-learner-game';
      const defaultPath = baseName.toLowerCase().endsWith('.pgn')
        ? baseName
        : `${baseName}.pgn`;
      const path = await save({
        defaultPath,
        filters: [{ name: 'PGN games', extensions: ['pgn'] }],
      });
      if (!path) return;
      const finalPath = await api.savePgnFile(path, pgn);
      setSavedPath(finalPath);
    } catch (err) {
      setSaveError(String(err));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Modal
      opened={opened}
      onClose={onClose}
      centered
      size="lg"
      title={
        <Stack gap={0}>
          <Text fw={800}>Share game</Text>
          <Text size="xs" c="dimmed">
            Export the PGN, copy the current FEN, or save the game to disk.
          </Text>
        </Stack>
      }
      styles={{
        content: {
          width: 540,
          height: 540,
          maxWidth: '92vw',
          maxHeight: '92vh',
        },
        body: {
          paddingTop: 8,
          overflowY: 'auto',
        },
      }}
    >
      <Tabs defaultValue="pgn">
        <Tabs.List grow mb="md">
          <Tabs.Tab value="pgn" leftSection={<IconFileText size={15} />}>
            PGN
          </Tabs.Tab>
          <Tabs.Tab value="fen" leftSection={<IconTarget size={15} />}>
            FEN
          </Tabs.Tab>
          <Tabs.Tab value="download" leftSection={<IconDownload size={15} />}>
            Download
          </Tabs.Tab>
        </Tabs.List>

        <Tabs.Panel value="pgn">
          <Textarea
            value={pgn}
            readOnly
            rows={15}
            aria-label="PGN export"
            styles={{ input: MONO_STYLE }}
          />
          <Group justify="space-between" mt="sm">
            <Text size="xs" c="dimmed">
              {pgn.length.toLocaleString()} characters
            </Text>
            <CopyButton value={pgn} timeout={1500}>
              {({ copied, copy }) => (
                <Button
                  size="xs"
                  color={copied ? 'teal' : 'blue'}
                  variant={copied ? 'light' : 'filled'}
                  leftSection={copied ? <IconCheck size={14} /> : <IconCopy size={14} />}
                  onClick={copy}
                  disabled={!pgn}
                >
                  {copied ? 'Copied' : 'Copy PGN'}
                </Button>
              )}
            </CopyButton>
          </Group>
        </Tabs.Panel>

        <Tabs.Panel value="fen">
          <Textarea
            value={fen}
            readOnly
            rows={5}
            aria-label="FEN export"
            styles={{ input: MONO_STYLE }}
          />
          <Group justify="space-between" mt="sm">
            <Text size="xs" c="dimmed">
              Position currently shown on the board.
            </Text>
            <CopyButton value={fen} timeout={1500}>
              {({ copied, copy }) => (
                <Button
                  size="xs"
                  color={copied ? 'teal' : 'blue'}
                  variant={copied ? 'light' : 'filled'}
                  leftSection={copied ? <IconCheck size={14} /> : <IconCopy size={14} />}
                  onClick={copy}
                  disabled={!fen}
                >
                  {copied ? 'Copied' : 'Copy FEN'}
                </Button>
              )}
            </CopyButton>
          </Group>
        </Tabs.Panel>

        <Tabs.Panel value="download">
          <Stack gap="md">
            <Text size="sm" c="dimmed">
              Save the full game as a PGN file. This uses the same PGN shown in the
              PGN tab.
            </Text>
            <TextInput
              label="File name"
              placeholder="my-game.pgn"
              value={fileName}
              onChange={(event) => setFileName(event.currentTarget.value)}
            />
            <Button
              leftSection={<IconDownload size={16} />}
              loading={saving}
              disabled={!pgn}
              onClick={handleDownload}
            >
              Save PGN file
            </Button>
            {savedPath && (
              <Alert color="teal" variant="light">
                <Text size="xs" style={{ wordBreak: 'break-all' }}>
                  Saved to {savedPath}
                </Text>
              </Alert>
            )}
            {saveError && (
              <Alert color="red" variant="light">
                <Text size="xs">{saveError}</Text>
              </Alert>
            )}
            <Text size="xs" c="dimmed">
              Tip: use the PGN tab to copy the game to the clipboard instead of saving
              a file.
            </Text>
          </Stack>
        </Tabs.Panel>
      </Tabs>
    </Modal>
  );
}
