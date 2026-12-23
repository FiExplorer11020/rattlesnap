import { serve } from "./http";

type User = { id: number; name: string };

const users = new Map<number, User>();

/* A tiny API: one route, no framework. */
export async function handler(req: Request): Promise<Response> {
  const id = Number(new URL(req.url).searchParams.get("id"));
  const user = users.get(id);
  if (!user) {
    return new Response(`no user ${id}`, { status: 404 });
  }
  return Response.json({ ...user, seen: Date.now() });
}

serve(handler, { port: 3000 });
