import type { TMessage, TSubmission } from 'librechat-data-provider';
import { createHost, createScheduler } from '../__fixtures__/resumable';
import { ResumableRun, startGeneration } from '../resumable';

const submission = {
  userMessage: { messageId: 'u-1', conversationId: 'c-1', isCreatedByUser: true, text: 'Hi' },
  initialResponse: { messageId: 'u-1_', conversationId: 'c-1' } as TMessage,
  conversation: { conversationId: 'c-1', endpoint: 'agents' },
  endpointOption: { endpoint: 'agents' },
} as unknown as TSubmission;

const httpError = (status: number, data: unknown) =>
  Object.assign(new Error('failed'), { response: { status, data, headers: {} } });

const setup = () => {
  const host = createHost();
  const run = new ResumableRun(createScheduler().scheduler);
  return { host, run };
};

describe('startGeneration', () => {
  it('resolves to the stream a start names', async () => {
    const { host, run } = setup();
    (host.start as jest.Mock).mockResolvedValue({
      streamId: 's-1',
      generationCreatedAt: 1000,
      generationProtocolVersion: 2,
    });
    await expect(startGeneration(run, host, submission)).resolves.toEqual({
      status: 'stream',
      streamId: 's-1',
      resumed: false,
      generationCreatedAt: 1000,
      generationProtocolVersion: 2,
    });
    expect(host.events.clearStepMaps).toHaveBeenCalled();
  });

  it('reports a settled v2 start', async () => {
    const { host, run } = setup();
    (host.start as jest.Mock).mockResolvedValue({
      status: 'settled',
      conversationId: 'c-1',
      generationProtocolVersion: 2,
    });
    await expect(startGeneration(run, host, submission)).resolves.toEqual({
      status: 'settled',
      conversationId: 'c-1',
      generationProtocolVersion: 2,
    });
  });

  it('writes the error card and idles the pane on a rejected start', async () => {
    const { host, run } = setup();
    const body = { message: 'forbidden' };
    (host.start as jest.Mock).mockRejectedValue(httpError(403, body));
    await expect(startGeneration(run, host, submission)).resolves.toBeNull();
    expect(host.events.showStartFailure).toHaveBeenCalledWith(submission, body);
    expect(host.pane.setIsSubmitting).toHaveBeenCalledWith(false);
    expect(host.pane.setSubmission).toHaveBeenCalledWith(null);
  });

  it('stops quietly once the pane abandons the start', async () => {
    const { host, run } = setup();
    const controller = new AbortController();
    (host.start as jest.Mock).mockImplementation(async () => {
      controller.abort();
      throw Object.assign(new Error('offline'), { code: 'ERR_NETWORK' });
    });
    await expect(startGeneration(run, host, submission, controller.signal)).resolves.toBeNull();
    expect(host.events.showStartFailure).not.toHaveBeenCalled();
  });
});
