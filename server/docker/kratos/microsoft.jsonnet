local claims = std.extVar('claims');
local email = if std.objectHas(claims, 'email') && claims.email != '' then claims.email
  else claims.preferred_username;

{
  identity: {
    traits: {
      email: email,
      [if std.objectHas(claims, 'name') then 'name']: claims.name,
    },
  },
}
