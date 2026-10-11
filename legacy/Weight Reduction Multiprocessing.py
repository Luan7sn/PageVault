import os
import shutil
import time
from multiprocessing import Pool, cpu_count
from PIL import Image
from tqdm import tqdm  # Import da barra de progresso

def processar_uma_imagem(dados):
    caminho_origem, caminho_final, max_width = dados
    extensoes_suportadas = ('.jpg', '.jpeg', '.png', '.bmp', '.tiff', '.webp')
    
    # Extrai o nome da pasta e do arquivo para exibir no progresso
    nome_pasta = os.path.basename(os.path.dirname(caminho_origem))
    nome_arquivo = os.path.basename(caminho_origem)
    descricao = f"{nome_pasta}/{nome_arquivo}"

    if not caminho_origem.lower().endswith(extensoes_suportadas):
        if not os.path.exists(caminho_final):
            shutil.copy2(caminho_origem, caminho_final)
        return False, descricao

    try:
        with Image.open(caminho_origem) as img:
            if img.mode in ("RGBA", "LA") or (img.mode == "P" and "transparency" in img.info):
                img = img.convert("RGBA")
            else:
                img = img.convert("RGB")
            
            if img.width > max_width:
                proporcao = max_width / float(img.width)
                nova_altura = int((float(img.height) * float(proporcao)))
                img = img.resize((max_width, nova_altura), Image.LANCZOS)
            
            caminho_final_webp = os.path.splitext(caminho_final)[0] + ".webp"
            img.save(caminho_final_webp, "WEBP", quality=75, method=6, optimize=True)
            return True, descricao
    except Exception as e:
        return False, f"ERRO: {descricao}"

def converter_pastas_para_cbz(pasta_destino):
    """
    Percorre a pasta de destino e transforma APENAS as pastas de capítulos em arquivos .cbz,
    preservando as pastas das séries intactas (mesmo que contenham a capa cover.jpg).
    """
    print("\nCompactando capítulos em arquivos .cbz...")
    
    for raiz, pastas, arquivos in os.walk(pasta_destino, topdown=False):
        for pasta in pastas:
            caminho_pasta_candidata = os.path.join(raiz, pasta)
            
            # 1. Verifica se esta pasta possui SUBPASTAS dentro dela.
            # Se tiver subpastas, trata-se de uma pasta de SÉRIE, não de capítulo.
            subitens = os.listdir(caminho_pasta_candidata)
            tem_subpastas = any(os.path.isdir(os.path.join(caminho_pasta_candidata, item)) for item in subitens)
            
            if tem_subpastas:
                continue  # Pula a pasta da série, mantendo-a como pasta normal

            # 2. Verifica se a pasta contém imagens do capítulo
            tem_imagens = any(f.lower().endswith(('.webp', '.jpg', '.jpeg', '.png')) for f in subitens)
            
            # Só converte se tiver imagens E for uma pasta "final" (sem subpastas)
            if tem_imagens:
                caminho_arquivo_zip = caminho_pasta_candidata
                caminho_arquivo_cbz = f"{caminho_arquivo_zip}.cbz"
                
                # Cria o arquivo .zip com as páginas do capítulo
                shutil.make_archive(caminho_arquivo_zip, 'zip', caminho_pasta_candidata)
                
                # Renomeia .zip para .cbz
                if os.path.exists(f"{caminho_arquivo_zip}.zip"):
                    if os.path.exists(caminho_arquivo_cbz):
                        os.remove(caminho_arquivo_cbz)
                    os.rename(f"{caminho_arquivo_zip}.zip", caminho_arquivo_cbz)
                
                # Apaga a pasta de imagens do capítulo após gerar o .cbz
                shutil.rmtree(caminho_pasta_candidata)

def otimizar_em_paralelo(origem, destino):
    inicio = time.time()
    MAX_WIDTH = 1600
    tarefas = []

    print("Mapeando arquivos...")
    for raiz, _, arquivos in os.walk(origem):
        relativo = os.path.relpath(raiz, origem)
        pasta_dest = os.path.join(destino, relativo)
        if not os.path.exists(pasta_dest):
            os.makedirs(pasta_dest)

        for arq in arquivos:
            caminho_in = os.path.join(raiz, arq)
            caminho_out = os.path.join(pasta_dest, arq)
            tarefas.append((caminho_in, caminho_out, MAX_WIDTH))

    total_arquivos = len(tarefas)
    print(f"Iniciando processamento de {total_arquivos} arquivos em {cpu_count()} núcleos...")

    otimizadas = 0
    with Pool(processes=cpu_count()) as pool:
        # imap_unordered consome as tarefas em tempo real conforme são concluídas
        # tqdm cria a barra de progresso dinamica no console
        com_progresso = tqdm(
            pool.imap_unordered(processar_uma_imagem, tarefas),
            total=total_arquivos,
            unit="img",
            dynamic_ncols=True
        )

        for sucesso, info in com_progresso:
            if sucesso:
                otimizadas += 1
            # Atualiza o texto dinâmico ao lado da barra com a pasta/arquivo atual
            com_progresso.set_postfix_str(f"Último: {info[:40]}", refresh=False)

    converter_pastas_para_cbz(destino)

    fim = time.time()
    tempo_total = fim - inicio

    # Converte o tempo total para minutos e segundos
    minutos, segundos = divmod(int(tempo_total), 60)
    horas, minutos = divmod(minutos, 60)

    if horas > 0:
        tempo_fmt = f"{horas}h {minutos}m {segundos}s"
    elif minutos > 0:
        tempo_fmt = f"{minutos}m {segundos}s"
    else:
        tempo_fmt = f"{tempo_total:.2f}s"

    print(f"\nConcluído! {otimizadas} imagens otimizadas em {tempo_fmt}.")

if __name__ == '__main__':
    ORIGEM = r"C:\Users\luans\Documents\Rorrim\Aniyomi"
    DESTINO = r"C:\Users\luans\Documents\Rorrim\Aniyomi Optimized"
    otimizar_em_paralelo(ORIGEM, DESTINO)