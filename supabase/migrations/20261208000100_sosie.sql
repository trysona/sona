-- Sona : « Lui dire coucou » au sosie musical.
--
-- Une demande d'ami ANONYME : tant qu'elle n'est pas acceptée, ni l'expéditeur ni le destinataire ne connaît
-- l'autre (ni pseudo, ni photo, ni identifiant). Aucune autre messagerie : c'est le flux d'amis existant.
--
-- Limite connue : en envoyant en plus des demandes par pseudo, on peut vérifier une supposition (la demande ne
-- crée pas de nouvelle ligne si c'est déjà la même personne). Les quotas d'envoi la bornent.

alter table public.friendships add column anonymous boolean not null default false;

-- Une ligne réutilisée par le flux normal, acceptée ou bloquée redevient nominative.
create function private.friendship_reset_anonymous() returns trigger
language plpgsql set search_path = '' as $$
begin
  if new.status in ('accepted', 'blocked') or (new.status = 'pending' and old.status <> 'pending') then
    new.anonymous := false;
  end if;
  return new;
end $$;
create trigger friendships_reset_anonymous before update on public.friendships
  for each row execute function private.friendship_reset_anonymous();

-- Les lignes anonymes en attente ne se lisent pas directement (elles contiennent les deux identifiants).
drop policy friendships_select on public.friendships;
create policy friendships_select on public.friendships for select to authenticated
  using ((not anonymous or status = 'accepted')
     and ((requester_id = auth.uid() and status in ('pending', 'accepted', 'blocked'))
       or (addressee_id = auth.uid() and status in ('pending', 'accepted'))));

create or replace function public.list_friend_requests() returns table (id uuid, direction text, user_id uuid, username text, display_name text, avatar_url text, created_at timestamptz)
language sql stable security definer set search_path = '' as $$
  select f.id, 'in',
         case when f.anonymous then null else p.id end,
         case when f.anonymous then null else p.username end,
         case when f.anonymous then 'Sosie musical' else p.display_name end,
         case when f.anonymous then null else p.avatar_url end,
         f.created_at
  from public.friendships f join public.profiles p on p.id = f.requester_id
  where f.addressee_id = auth.uid() and f.status = 'pending' and not f.ignored
    and private.is_active(auth.uid()) and private.is_visible(p.id)
  union all
  select f.id, 'out',
         case when f.anonymous then null else p.id end,
         case when f.anonymous then null else p.username end,
         case when f.anonymous then 'Sosie musical' else p.display_name end,
         case when f.anonymous then null else p.avatar_url end,
         f.created_at
  from public.friendships f join public.profiles p on p.id = f.addressee_id
  where f.requester_id = auth.uid() and f.status in ('pending', 'declined')
    and private.is_active(auth.uid()) and private.is_visible(p.id)
  order by created_at desc
$$;

-- Où en est p_from avec p_to : none, pending (demande envoyée, refus compris) ou friends.
-- Une demande reçue de p_to reste « none » : dire coucou en retour l'accepte.
create function public.service_sosie_state(p_from uuid, p_to uuid) returns text
language plpgsql stable security definer set search_path = '' as $$
begin
  perform private.only_service();
  if private.are_friends(p_from, p_to) then return 'friends'; end if;
  if exists (select 1 from public.friendships f
             where f.requester_id = p_from and f.addressee_id = p_to and f.status in ('pending', 'declined')) then
    return 'pending';
  end if;
  return 'none';
end $$;

-- Mêmes règles que private.request_friend (blocage, refus de 30 jours, réglage « qui peut m'inviter »,
-- quotas), mais la demande est anonyme. La réponse ne dit jamais pourquoi rien n'est parti.
create function public.service_sosie_hello(p_from uuid, p_to uuid) returns text
language plpgsql security definer set search_path = '' as $$
declare
  v_row public.friendships;
  v_setting text;
  v_existing boolean;
begin
  perform private.only_service();
  perform private.require_social(p_from);
  if p_to is null or p_to = p_from or not private.is_visible(p_to) or private.is_blocked_between(p_from, p_to) then
    return 'pending';
  end if;
  perform private.rate_limit('friend_req:' || p_from, private.max_requests_per_day(), interval '1 day');
  perform private.rate_limit('friend_req_min:' || p_from, 6, interval '1 minute');

  select * into v_row from public.friendships f
   where least(f.requester_id, f.addressee_id) = least(p_from, p_to)
     and greatest(f.requester_id, f.addressee_id) = greatest(p_from, p_to);
  v_existing := found;

  if v_existing then
    if v_row.status = 'accepted' then return 'friends'; end if;
    -- L'autre m'avait déjà invité : les deux ont dit oui.
    if v_row.status = 'pending' and v_row.requester_id = p_to then
      if private.friend_count(p_from) >= private.max_friends() or private.friend_count(p_to) >= private.max_friends() then return 'pending'; end if;
      update public.friendships set status = 'accepted', ignored = false, responded_at = now() where id = v_row.id;
      perform private.notify(p_to, 'friend_accepted', jsonb_build_object('user_id', p_from));
      return 'friends';
    end if;
    if v_row.status = 'pending' then return 'pending'; end if;
    if v_row.status = 'declined' and v_row.responded_at > now() - interval '30 days' then return 'pending'; end if;
  end if;

  select who_can_request into v_setting from public.privacy_settings where user_id = p_to;
  if v_setting = 'nobody' then return 'pending'; end if;
  if v_setting = 'friends_of_friends' and not private.common_friend(p_from, p_to) then return 'pending'; end if;
  if private.friend_count(p_from) >= private.max_friends() then raise exception 'friends_limit' using errcode = 'P0001'; end if;
  if (select count(*) from public.friendships f where f.addressee_id = p_to and f.status = 'pending') >= private.max_pending_incoming() then return 'pending'; end if;

  if v_existing then
    -- En deux temps : le premier rend la ligne « en attente » (le déclencheur la remet nominative), le second la masque.
    update public.friendships set requester_id = p_from, addressee_id = p_to, status = 'pending', ignored = false,
           created_at = now(), responded_at = null where id = v_row.id;
    update public.friendships set anonymous = true where id = v_row.id;
  else
    insert into public.friendships (requester_id, addressee_id, anonymous) values (p_from, p_to, true);
  end if;
  -- La notification ne dit pas de qui elle vient.
  perform private.notify(p_to, 'friend_request', jsonb_build_object('sosie', true));
  return 'pending';
end $$;

-- Export RGPD : le nom de l'autre n'apparaît pas tant que la demande anonyme n'est pas acceptée.
create or replace function private.export_data(v_me uuid) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
begin
  return jsonb_build_object(
    'exported_at', now(),
    'profile', (select to_jsonb(p) - 'id' from public.profiles p where p.id = v_me),
    'settings', (select to_jsonb(s) - 'user_id' from public.user_settings s where s.user_id = v_me),
    'privacy', (select to_jsonb(s) - 'user_id' from public.privacy_settings s where s.user_id = v_me),
    'connected_services', coalesce((select jsonb_agg(jsonb_build_object('provider', c.provider, 'username', c.external_username, 'connected_at', c.connected_at))
                                    from public.connected_services c where c.user_id = v_me), '[]'),
    'passkeys', coalesce((select jsonb_agg(jsonb_build_object('device', k.device_name, 'created_at', k.created_at)) from public.passkey_credentials k where k.user_id = v_me), '[]'),
    'friendships', coalesce((select jsonb_agg(jsonb_build_object('status', f.status, 'since', f.created_at,
                               'with', case when f.anonymous then null else (select p.username from public.profiles p where p.id = case when f.requester_id = v_me then f.addressee_id else f.requester_id end) end,
                               'sent_by_me', f.requester_id = v_me))
                             from public.friendships f
                             where v_me in (f.requester_id, f.addressee_id)
                               and not (f.status = 'blocked' and f.addressee_id = v_me)
                               and not (f.status = 'declined' and f.requester_id = v_me)), '[]'),
    'notifications', coalesce((select jsonb_agg(to_jsonb(n) - 'user_id') from public.notifications n where n.user_id = v_me), '[]'),
    'reports_made', coalesce((select jsonb_agg(jsonb_build_object('target_type', r.target_type, 'reason', r.reason, 'status', r.status, 'created_at', r.created_at))
                              from public.reports r where r.reporter_id = v_me), '[]'),
    'sanctions', coalesce((select jsonb_agg(to_jsonb(s) - 'user_id') from public.sanctions s where s.user_id = v_me), '[]'),
    'appeals', coalesce((select jsonb_agg(to_jsonb(a) - 'user_id') from public.appeals a where a.user_id = v_me), '[]')
  );
end $$;

-- Les fonctions créées après « grants » doivent être fermées à la main : serveur seulement.
revoke all on function public.service_sosie_state(uuid, uuid), public.service_sosie_hello(uuid, uuid) from public, anon, authenticated;
revoke all on function private.friendship_reset_anonymous() from public, anon, authenticated;
grant execute on function public.service_sosie_state(uuid, uuid), public.service_sosie_hello(uuid, uuid) to service_role;
