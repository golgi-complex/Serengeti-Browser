(function () {
  'use strict';
  const core = window.SerengetiCore;
  const bridge = window.serengetiPage;
  const params = new URLSearchParams(location.search);
  const target = params.get('url') || '';
  const code = Number(params.get('code') || 0);
  const rawDescription = params.get('description') || '';
  const lang = params.get('lang') === 'en' ? 'en' : 'ru';
  const dark = params.get('dark');
  if (dark === '1') document.documentElement.dataset.theme = 'dark';
  else if (dark === '0') document.documentElement.dataset.theme = 'light';
  document.documentElement.lang = lang;
  const host = core.hostOf(target);

  const T = (ru, en) => (lang === 'en' ? en : ru);
  let reason;
  if (code === -105 || /NAME_NOT_RESOLVED/i.test(rawDescription)) {
    reason = T(`Сервер с именем «${host || 'сайт'}» не найден. Проверьте адрес и подключение к интернету.`, `The server with the host name “${host || 'site'}” could not be found. Check the address and your internet connection.`);
  } else if (code === -106 || /INTERNET_DISCONNECTED/i.test(rawDescription)) {
    reason = T('Нет подключения к интернету. Проверьте сеть и попробуйте снова.', 'You are not connected to the internet. Check your network and try again.');
  } else if (code === -102 || /CONNECTION_REFUSED/i.test(rawDescription)) {
    reason = T('Сервер отклонил запрос на подключение. Возможно, сайт временно недоступен.', 'The server refused the connection. The website may be temporarily unavailable.');
  } else if (code === -118 || /TIMED_OUT/i.test(rawDescription)) {
    reason = T('Сервер слишком долго не отвечает. Попробуйте повторить попытку позже.', 'The server took too long to respond. Try again later.');
  } else if (code === -200 || code === -202 || /CERT/i.test(rawDescription)) {
    reason = T('Не удалось установить защищённое соединение с сервером. Его сертификат недействителен или не вызывает доверия.', 'A secure connection to the server could not be established. Its certificate is invalid or not trusted.');
  } else if (code === -6 || /FILE_NOT_FOUND/i.test(rawDescription)) {
    reason = T('Файл не найден. Возможно, он был перемещён или удалён.', 'The file could not be found. It may have been moved or deleted.');
  } else {
    reason = T('Произошла ошибка при загрузке страницы. Проверьте подключение к интернету и повторите попытку.', 'An error occurred while loading the page. Check your internet connection and try again.');
  }

  document.getElementById('err-title').textContent = T('Не удаётся открыть страницу', 'This page couldn’t be opened');
  document.getElementById('err-text').textContent = reason;
  document.getElementById('err-url').textContent = target;
  document.getElementById('err-retry').textContent = T('Повторить', 'Try Again');
  document.getElementById('err-back').textContent = T('Назад', 'Go Back');
  document.getElementById('err-start').textContent = T('На стартовую страницу', 'Start Page');
  document.getElementById('err-code').textContent = code ? T(`Код ошибки: ${code}`, `Error code: ${code}`) : rawDescription;

  const action = (payload) => {
    if (bridge) bridge.action(payload).catch(() => {});
  };
  document.getElementById('err-retry').addEventListener('click', () => {
    if (bridge) action({ type: 'error-retry', url: target });
    else location.reload();
  });
  document.getElementById('err-back').addEventListener('click', () => action({ type: 'error-back' }));
  document.getElementById('err-start').addEventListener('click', () => action({ type: 'error-start' }));
})();
