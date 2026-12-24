-- Sona : espace d'équipe. Admins et modérateurs (dont le community manager) s'envoient
-- des tâches, des notes, des fichiers (par lien) et des propositions d'annonce.
-- La table est fermée aux clients : tout passe par les fonctions ci-dessous.

create table public.team_items (
  id uuid primary key default gen_random_uuid(),
  from_id uuid not null references public.profiles (id) on delete cascade,
  to_id uuid not null references public.profiles (id) on delete cascade,
  kind text not null check (kind in ('task', 'note', 'file', 'announcement')),
  title text not null check (char_length(btrim(title)) between 1 and 80),
  body text not null default '' check (char_length(body) <= 1500),
  url text check (url is null or (url ~ '^https://[^[:space:]]+$' and char_length(url) <= 500)),
  due_on date,
  done_at timestamptz,
  created_at timestamptz not null default now()
);
create index team_items_to_idx on public.team_items (to_id, created_at desc);
alter table public.team_items enable row level security;
revoke all on public.team_items from anon, authenticated;
grant all on public.team_items to service_role;

create function public.team_members() returns table (id uuid, username text, role public.user_role)
language plpgsql stable security definer set search_path = '' as $$
begin
  if not public.is_staff() then raise exception 'forbidden' using errcode = '42501'; end if;
  return query
    select p.id, p.username::text, p.role from public.profiles p
    where p.role in ('moderator', 'admin') and p.status = 'active'
    order by p.role desc, p.username;
end $$;

-- Ce que j'ai reçu et ce que j'ai envoyé ; l'admin voit tout.
create function public.team_list() returns table (
  id uuid, from_id uuid, from_name text, to_id uuid, to_name text, kind text,
  title text, body text, url text, due_on date, done_at timestamptz, created_at timestamptz
)
language plpgsql stable security definer set search_path = '' as $$
begin
  if not public.is_staff() then raise exception 'forbidden' using errcode = '42501'; end if;
  return query
    select t.id, t.from_id, f.username::text, t.to_id, r.username::text, t.kind,
           t.title, t.body, t.url, t.due_on, t.done_at, t.created_at
    from public.team_items t
    join public.profiles f on f.id = t.from_id
    join public.profiles r on r.id = t.to_id
    where public.is_admin() or auth.uid() in (t.from_id, t.to_id)
    order by (t.done_at is not null), t.created_at desc
    limit 200;
end $$;

create function public.team_add(p_to uuid, p_kind text, p_title text, p_body text default '', p_url text default null, p_due date default null)
returns uuid
language plpgsql security definer set search_path = '' as $$
declare
  v_id uuid;
begin
  if not public.is_staff() then raise exception 'forbidden' using errcode = '42501'; end if;
  if not exists (select 1 from public.profiles p where p.id = p_to and p.role in ('moderator', 'admin') and p.status = 'active') then
    raise exception 'recipient_not_staff' using errcode = '22023';
  end if;
  insert into public.team_items (from_id, to_id, kind, title, body, url, due_on)
  values (auth.uid(), p_to, p_kind, btrim(p_title), coalesce(btrim(p_body), ''), nullif(btrim(p_url), ''), p_due)
  returning id into v_id;
  return v_id;
end $$;

create function public.team_done(p_id uuid, p_done boolean) returns void
language plpgsql security definer set search_path = '' as $$
begin
  if not public.is_staff() then raise exception 'forbidden' using errcode = '42501'; end if;
  update public.team_items set done_at = case when p_done then now() end
   where id = p_id and (public.is_admin() or to_id = auth.uid());
  if not found then raise exception 'forbidden' using errcode = '42501'; end if;
end $$;

create function public.team_delete(p_id uuid) returns void
language plpgsql security definer set search_path = '' as $$
begin
  if not public.is_staff() then raise exception 'forbidden' using errcode = '42501'; end if;
  delete from public.team_items where id = p_id and (public.is_admin() or from_id = auth.uid());
  if not found then raise exception 'forbidden' using errcode = '42501'; end if;
end $$;

revoke all on function public.team_members(), public.team_list(), public.team_add(uuid, text, text, text, text, date),
  public.team_done(uuid, boolean), public.team_delete(uuid) from public, anon;
grant execute on function public.team_members(), public.team_list(), public.team_add(uuid, text, text, text, text, date),
  public.team_done(uuid, boolean), public.team_delete(uuid) to authenticated, service_role;
