-- O que resolve um download que falhou, para a tela mostrar o botão certo.
ALTER TABLE downloads ADD COLUMN fix TEXT;
