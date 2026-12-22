import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Loader, Overlay, Paper, Portal, Progress, Stack, Text } from "@mantine/core";
import { Rocket } from "lucide-react";

type Step = { stage: string; done: number | null; total: number | null };

/**
 * Covers the whole window while the site is being published, with the
 * current step (`publish-progress` events), so it is clear something is
 * going on even with the sidebar folded, and nothing is edited meanwhile.
 */
export function PublishOverlay() {
  const [step, setStep] = useState<Step>({ stage: "準備しています", done: null, total: null });
  useEffect(() => {
    const off = listen<Step>("publish-progress", (e) => setStep(e.payload));
    return () => void off.then((f) => f());
  }, []);
  const uploading = step.total !== null && step.total > 0 && step.done !== null;
  return (
    <Portal>
      <Overlay fixed blur={2} backgroundOpacity={0.35} zIndex={400} center>
        <Paper shadow="lg" radius="md" p="xl" w={360} role="status" aria-live="polite">
          <Stack gap="md" align="center">
            <Rocket size={28} color="var(--accent)" />
            <Text fw={600}>サイトを公開しています</Text>
            {uploading ? (
              <Stack gap={6} w="100%">
                <Progress value={(step.done! / step.total!) * 100} size="md" animated />
                <Text size="sm" c="dimmed" ta="center">
                  {step.stage}（{step.done} / {step.total}）
                </Text>
              </Stack>
            ) : (
              <Stack gap={8} align="center">
                <Loader size="sm" type="dots" />
                <Text size="sm" c="dimmed">
                  {step.stage}
                </Text>
              </Stack>
            )}
          </Stack>
        </Paper>
      </Overlay>
    </Portal>
  );
}
