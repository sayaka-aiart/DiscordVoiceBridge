const sessions = new WeakMap();
const { randomUUID } = require("node:crypto");
const {
  ActionRowBuilder,
  ButtonBuilder,
  ButtonStyle,
  escapeMarkdown,
  ApplicationCommandType,
  ChannelType,
  Events,
  MessageFlags,
} = require("discord.js");
const { entersState, VoiceConnectionStatus } = require("@discordjs/voice");

const definitions = [
  {
    name: "join",
    description: "自分が参加中のボイスチャンネルに Voice Bridge を呼びます",
  },
  {
    name: "leave",
    description:
      "同じボイスチャンネルの Voice Bridge を退出させ、全員の出力を停止します",
  },
];

async function register(guild) {
  const existing = await guild.commands.fetch();
  for (const command of definitions) {
    // This bot may also have unrelated commands. Never replace the entire list.
    if (
      !existing.some(
        (c) =>
          c.type === ApplicationCommandType.ChatInput &&
          c.name === command.name,
      )
    )
      await guild.commands.create(command);
  }
}

async function handle(interaction, bridge) {
  if (interaction.isButton?.() && interaction.inCachedGuild()) {
    const match = /^bridge:(list|leave):([a-f0-9-]+)$/.exec(
      interaction.customId,
    );
    if (!match) return;
    const reply = (content) =>
      interaction.reply({
        content,
        flags: MessageFlags.Ephemeral,
        allowedMentions: { parse: [] },
      });
    if (
      sessions.get(bridge.connection()) !== match[2] ||
      interaction.channelId !== bridge.current()
    )
      return reply(
        "この通話は終了しました。最新の参加メッセージを使ってください。",
      );
    if (
      interaction.guild.voiceStates.cache.get(interaction.user.id)
        ?.channelId !== bridge.current()
    )
      return reply("同じボイスチャンネルに参加している人だけが操作できます。");
    if (match[1] === "leave") {
      bridge.leave();
      return reply("全員の音声出力を停止し、Bot が退出しました。");
    }
    const members = bridge.people();
    const lines = ["参加者 " + members.length + " 人"];
    for (const [index, person] of members.entries()) {
      const line =
        escapeMarkdown(person.name.replace(/[\r\n]/g, " ")) +
        "  ·  " +
        person.id;
      if (lines.join("\n").length + line.length > 1900) {
        lines.push("ほか " + (members.length - index) + " 人");
        break;
      }
      lines.push(line);
    }
    return reply(lines.join("\n"));
  }
  if (
    !interaction.isChatInputCommand() ||
    !interaction.inCachedGuild() ||
    !definitions.some((c) => c.name === interaction.commandName)
  )
    return;
  await interaction.deferReply({ flags: MessageFlags.Ephemeral });
  const reply = (text) =>
    interaction.editReply({ content: text, allowedMentions: { parse: [] } });
  const { guild, user } = interaction;
  const id = guild.voiceStates.cache.get(user.id)?.channelId;
  if (!id || guild.channels.cache.get(id)?.type !== ChannelType.GuildVoice)
    return reply("先に通常のボイスチャンネルに参加してください。");
  const active = bridge.current();
  if (active && active !== id)
    return reply("Bot は別のチャンネルで使用中です。移動や退出はできません。");
  if (interaction.commandName === "leave") {
    if (!active) return reply("Bot は参加していません。");
    bridge.leave();
    return reply("音声出力を停止し、退出しました。");
  }
  if (active)
    return reply(bridge.ready() ? "すでに参加しています。" : "接続中です。");
  let connection;
  try {
    connection = bridge.join(id);
    await entersState(connection, VoiceConnectionStatus.Ready, 25000);
  } catch {
    if (connection && bridge.connection() === connection) bridge.leave();
    return reply(
      "参加できませんでした。Bot の「チャンネルを見る」「接続」権限と接続状態を確認してください。",
    );
  }
  if (bridge.connection() !== connection || !bridge.ready())
    return reply("接続が終了しました。");
  return reply(
    "参加しました。音声出力は、本人の同意を得てから Bot を起動した PC の操作画面で選択してください。",
  );
}

function install(client, bridge, report) {
  const sync = (guild) =>
    register(guild).catch(() =>
      report(
        "スラッシュコマンドの登録に失敗しました。Bot の招待設定を確認してください。",
      ),
    );
  client.once(Events.ClientReady, () => {
    for (const guild of client.guilds.cache.values()) sync(guild);
  });
  client.on(Events.GuildCreate, sync);
  client.on(Events.InteractionCreate, (i) =>
    handle(i, bridge).catch(() =>
      report(
        "Discord への応答に失敗しました。操作画面で接続状態を確認してください。",
      ),
    ),
  );
}
function announceOnJoin(vc, channel, url, isCurrent, report) {
  vc.once(VoiceConnectionStatus.Ready, async () => {
    if (!isCurrent()) return;
    try {
      const session = randomUUID();
      sessions.set(vc, session);
      const buttons = new ActionRowBuilder().addComponents(
        new ButtonBuilder()
          .setLabel("設定画面を開く")
          .setStyle(ButtonStyle.Link)
          .setURL(url),
        new ButtonBuilder()
          .setLabel("参加者一覧")
          .setStyle(ButtonStyle.Secondary)
          .setCustomId("bridge:list:" + session),
        new ButtonBuilder()
          .setLabel("Botを退出")
          .setStyle(ButtonStyle.Danger)
          .setCustomId("bridge:leave:" + session),
      );
      const payload = {
        content:
          "🎙️ Voice Bridge が参加しました。\n音声出力の設定はこちら → " +
          url +
          "\nBot を起動した PC で開いてください。",
        allowedMentions: { parse: [] },
      };
      try {
        await channel.send({ ...payload, components: [buttons] });
      } catch (error) {
        // If the local link is rejected as a button, retain the plain URL.
        if (error.code !== 50035 || !isCurrent()) throw error;
        buttons.setComponents(...buttons.components.slice(1));
        await channel.send({ ...payload, components: [buttons] });
      }
    } catch {
      if (isCurrent())
        report(
          "設定URLを投稿できませんでした。音声チャンネルで Bot の「メッセージを送信」権限を確認してください。",
        );
    }
  });
}
module.exports = { install, register, handle, announceOnJoin };
