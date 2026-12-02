export type IdentityText = {
  id: number;
  text: string;
  type: 'info' | 'error' | 'success';
  context?: Record<string, unknown>;
};

export type IdentityNode = {
  type: string;
  group: string;
  attributes: {
    name?: string;
    type?: string;
    value?: unknown;
  };
  messages: IdentityText[];
  meta: { label?: IdentityText };
};

export type IdentityFlow = {
  id: string;
  ui: {
    nodes: IdentityNode[];
    messages?: IdentityText[];
  };
};

export type IdentityLoginRequest =
  | { method: 'password'; identifier: string; password: string; csrf_token: string }
  | { method: 'oidc'; provider: string; csrf_token: string };

export type IdentityLogoutFlow = {
  logout_token: string;
};
