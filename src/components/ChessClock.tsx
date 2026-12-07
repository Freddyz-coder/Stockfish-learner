import { Badge, Button, Group, NumberInput, Paper, Stack, Text } from '@mantine/core';
import { IconRefresh } from '@tabler/icons-react';

export type ClockColor = 'white' | 'black';

function formatClock(ms: number): string {
  if (ms < 10_000) {
    const tenths = Math.floor(Math.max(0, ms) / 100) / 10;
    return `${tenths.toFixed(1)}s`;
  }

  const totalSeconds = Math.max(0, Math.ceil(ms / 1000));
  const hours = Math.floor(totalSeconds / 3600);
  const minutes = Math.floor((totalSeconds % 3600) / 60);
  const seconds = totalSeconds % 60;

  if (hours > 0) {
    return `${hours}:${String(minutes).padStart(2, '0')}:${String(seconds).padStart(2, '0')}`;
  }
  return `${minutes}:${String(seconds).padStart(2, '0')}`;
}

interface ClockCardProps {
  label: string;
  color: ClockColor;
  ms: number;
  active: boolean;
  expired: boolean;
  incrementSeconds: number;
  gameOver: boolean;
}

function ClockCard({
  label,
  color,
  ms,
  active,
  expired,
  incrementSeconds,
  gameOver,
}: ClockCardProps) {
  const lowTime = ms > 0 && ms <= 20_000;

  return (
    <Paper
      py={6}
      px="sm"
      radius="md"
      bg="#181d28"
      style={{
        border: `1px solid ${active ? '#3b82f6' : expired ? '#ef4444' : '#262f42'}`,
        boxShadow: active ? '0 0 0 1px rgba(59, 130, 246, 0.35)' : undefined,
        opacity: gameOver && !expired ? 0.72 : 1,
        transition: 'border-color 140ms ease, box-shadow 140ms ease',
      }}
    >
      <Group justify="space-between" wrap="nowrap" gap="sm">
        <Group gap={7} wrap="nowrap">
          <span
            aria-hidden
            style={{
              width: 10,
              height: 10,
              borderRadius: '50%',
              backgroundColor: color === 'white' ? '#f8fafc' : '#111827',
              border: '1px solid #64748b',
              flexShrink: 0,
            }}
          />
          <Text size="xs" fw={700} c="dimmed" tt="uppercase">
            {label}
          </Text>
          <Badge size="xs" variant="light" color="gray">
            +{incrementSeconds}s
          </Badge>
        </Group>
        <Text
          fz={24}
          fw={800}
          c={expired ? 'red' : active ? '#f8fafc' : '#94a3b8'}
          style={{ fontVariantNumeric: 'tabular-nums', letterSpacing: 0.4 }}
        >
          {formatClock(ms)}
        </Text>
      </Group>
      {lowTime && !expired && (
        <Text size="xs" c="red" ta="right" mt={2}>
          Low on time
        </Text>
      )}
    </Paper>
  );
}

interface ClockStripProps {
  whiteMs: number;
  blackMs: number;
  active: ClockColor | null;
  expired: ClockColor | null;
  incrementSeconds: number;
  gameOver: boolean;
}

export function ClockStrip({
  whiteMs,
  blackMs,
  active,
  expired,
  incrementSeconds,
  gameOver,
}: ClockStripProps) {
  return (
    <Group grow gap="sm" wrap="nowrap">
      <ClockCard
        label="White"
        color="white"
        ms={whiteMs}
        active={active === 'white'}
        expired={expired === 'white'}
        incrementSeconds={incrementSeconds}
        gameOver={gameOver}
      />
      <ClockCard
        label="Black"
        color="black"
        ms={blackMs}
        active={active === 'black'}
        expired={expired === 'black'}
        incrementSeconds={incrementSeconds}
        gameOver={gameOver}
      />
    </Group>
  );
}

interface ClockControlsProps {
  minutes: number;
  increment: number;
  onMinutesChange: (value: number) => void;
  onIncrementChange: (value: number) => void;
  onReset: () => void;
}

export function ClockControls({
  minutes,
  increment,
  onMinutesChange,
  onIncrementChange,
  onReset,
}: ClockControlsProps) {
  return (
    <Stack gap="xs">
      <Group justify="space-between" align="center">
        <Text fw={700} size="sm">
          Time control
        </Text>
        <Text size="xs" c="dimmed">
          Start game or first move
        </Text>
      </Group>
      <Group gap="xs" align="flex-end" wrap="nowrap">
        <NumberInput
          label="Minutes"
          size="xs"
          w={98}
          min={1}
          max={180}
          value={minutes}
          onChange={(value) => {
            if (typeof value === 'number') onMinutesChange(value);
          }}
        />
        <NumberInput
          label="Increment (s)"
          size="xs"
          w={120}
          min={0}
          max={60}
          value={increment}
          onChange={(value) => {
            if (typeof value === 'number') onIncrementChange(value);
          }}
        />
        <Button
          size="xs"
          variant="default"
          leftSection={<IconRefresh size={14} />}
          onClick={onReset}
          style={{ flex: 1 }}
        >
          Reset clock
        </Button>
      </Group>
      <Text size="xs" c="dimmed">
        Reset applies these values. The clock starts on Start game or on the first move.
      </Text>
    </Stack>
  );
}
